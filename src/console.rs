//! The console: every line goes to the USB serial port and into [`RING`],
//! the most recent output, which the web page reads ([`crate::net::web`]).
//! [`println!`] and the `log` records of the libraries both come through
//! here.

use core::cell::RefCell;
use core::fmt::{self, Write};

use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};
use esp_println::Printer;

/// Bytes of output kept for the web page.
const SIZE: usize = 8192;
/// The longest line; the rest of a longer one is cut.
const LINE: usize = 256;

/// The recent output, written by both cores.
static RING: Mutex<CriticalSectionRawMutex, RefCell<Ring>> = Mutex::new(RefCell::new(Ring {
    buf: [0; SIZE],
    written: 0,
}));

struct Ring {
    buf: [u8; SIZE],
    /// Bytes written since boot: the offset of the next one.
    written: u64,
}

impl Ring {
    fn push(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.buf[(self.written % SIZE as u64) as usize] = b;
            self.written += 1;
        }
    }

    /// The offset of the oldest byte still kept.
    fn oldest(&self) -> u64 {
        self.written.saturating_sub(SIZE as u64)
    }
}

/// The output there is to read from offset `from` on: where it starts and
/// where it ends now. An offset older than the ring, or past the end (the
/// board restarted since), starts at the oldest byte kept.
pub(crate) fn span(from: u64) -> (u64, u64) {
    RING.lock(|ring| {
        let ring = ring.borrow();
        let start = if from < ring.oldest() || from > ring.written {
            ring.oldest()
        } else {
            from
        };
        (start, ring.written)
    })
}

/// Copies output from offset `from` into `out`, as much as fits, and returns
/// how many bytes: none if it is no longer kept.
pub(crate) fn read(from: u64, out: &mut [u8]) -> usize {
    RING.lock(|ring| {
        let ring = ring.borrow();
        if from < ring.oldest() || from > ring.written {
            return 0;
        }
        let n = out.len().min((ring.written - from) as usize);
        for (i, o) in out[..n].iter_mut().enumerate() {
            *o = ring.buf[((from + i as u64) % SIZE as u64) as usize];
        }
        n
    })
}

/// One line, formatted before it is copied out, so the lock is held only for
/// the copy.
struct Line {
    buf: [u8; LINE],
    len: usize,
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let n = s.len().min(LINE - 1 - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

/// Writes one line to the serial port and the ring. Use [`println!`].
pub(crate) fn line(args: fmt::Arguments) {
    let mut line = Line {
        buf: [0; LINE],
        len: 0,
    };
    let _ = line.write_fmt(args);
    line.buf[line.len] = b'\n';
    let bytes = &line.buf[..=line.len];
    Printer::write_bytes(bytes);
    RING.lock(|ring| ring.borrow_mut().push(bytes));
}

/// Like `esp_println::println!`, but also into the ring.
macro_rules! println {
    ($($arg:tt)*) => { $crate::console::line(format_args!($($arg)*)) };
}
pub(crate) use println;

/// Sends the libraries' `log` records through [`line`].
struct Logger;

impl log::Log for Logger {
    fn enabled(&self, _: &log::Metadata) -> bool {
        // Filtered by `log` already.
        true
    }

    fn log(&self, record: &log::Record) {
        line(format_args!("{} - {}", record.level(), record.args()));
    }

    fn flush(&self) {}
}

/// Installs the logger, at the level `ESP_LOG` names (`.cargo/config.toml`).
pub(crate) fn init() {
    let level = option_env!("ESP_LOG")
        .and_then(|l| l.parse().ok())
        .unwrap_or(log::LevelFilter::Info);
    log::set_logger(&Logger).expect("logger set once");
    log::set_max_level(level);
}
