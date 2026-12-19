//! A small web server on port 80, on both networks: `/` the page with the
//! controls and the console, over the API in [`super::api`]. The page
//! listens to `/events` (server-sent events): `state` whenever the controls'
//! state changes, and `log` with new console output (`from`, the offset it
//! starts at, `log` the text; the event id is the offset after it, which
//! the browser sends back as `Last-Event-ID` when it reconnects). On the
//! access point anything else is redirected to the page: that is how a
//! phone's connectivity check finds the captive portal ([`super::dns`]).

use core::fmt::Write;
use core::net::Ipv4Addr;

use embassy_net::Stack;
use embassy_net::tcp::TcpSocket;
use embassy_time::{Duration, Instant, Timer};

use super::api;
use crate::console;

pub(super) const PORT: u16 = 80;
/// Connections each network takes at once: an open page's event stream,
/// and room for its other requests (or a second page).
pub(super) const SOCKETS: usize = 3;

/// How long a client may leave sent data unacknowledged before it is
/// dropped (an event stream may be idle for longer).
const TIMEOUT: Duration = Duration::from_secs(10);
/// The buffer the API's answers are written into, and the console output
/// escaped on its way out.
const CHUNK: usize = 512;
/// Console bytes escaped at a time: at most 6 bytes each escaped, so they
/// fit in the rest of the buffer.
const RAW: usize = 64;
/// How often an event stream looks for new output or a changed state.
const TICK: Duration = Duration::from_millis(200);
/// The longest an event stream stays silent: a comment then shows whether
/// the client is still there.
const KEEPALIVE: Duration = Duration::from_secs(15);

const PAGE: &str = include_str!("pages/index.html");
/// The looks the page offers, and its pictures (generated).
const LOOKS: &str = include_str!("pages/looks.js");

/// Answers one connection at a time; [`SOCKETS`] of these run per network.
/// `portal`: the address everything unknown is redirected to (on the
/// access point).
#[embassy_executor::task(pool_size = 2 * SOCKETS)]
pub(super) async fn web_task(stack: Stack<'static>, portal: Option<Ipv4Addr>) {
    let mut rx = [0u8; 1024];
    let mut tx = [0u8; 1024];
    let mut request = [0u8; 768];
    let mut chunk = [0u8; CHUNK];
    loop {
        let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
        socket.set_timeout(Some(TIMEOUT));
        if socket.accept(PORT).await.is_ok() {
            let _ = answer(&mut socket, &mut request, &mut chunk, portal).await;
            // Close our side and wait for the client to close its own (it
            // does once it has the answer): the socket is free again at
            // once, without cutting the answer short.
            socket.close();
            while let Ok(1..) = socket.read(&mut request).await {}
        }
        socket.abort();
        let _ = socket.flush().await;
    }
}

async fn answer(
    socket: &mut TcpSocket<'_>,
    request: &mut [u8],
    chunk: &mut [u8],
    portal: Option<Ipv4Addr>,
) -> Result<(), embassy_net::tcp::Error> {
    // The request line and headers; a body isn't used.
    let mut len = 0;
    while !request[..len].windows(4).any(|w| w == b"\r\n\r\n") && len < request.len() {
        match socket.read(&mut request[len..]).await? {
            0 => return Ok(()),
            n => len += n,
        }
    }
    let request = &request[..len];
    let line = request.split(|&b| b == b'\n').next().unwrap_or(&[]);
    let mut words = line.split(|&b| b == b' ');
    let method = words.next().unwrap_or(&[]);
    let path = core::str::from_utf8(words.next().unwrap_or(&[])).unwrap_or("");

    if path == "/" {
        send(socket, b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n").await?;
        send(socket, PAGE.as_bytes()).await
    } else if path == "/looks.js" {
        send(
            socket,
            b"HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nConnection: close\r\n\r\n",
        )
        .await?;
        send(socket, LOOKS.as_bytes()).await
    } else if path == "/options" {
        json(socket, chunk, |t| api::options(t)).await
    } else if path == "/events" {
        let from = header(request, "Last-Event-ID")
            .and_then(|f| f.parse().ok())
            .unwrap_or(0);
        events(socket, chunk, from).await
    } else if let Some(query) = path.strip_prefix("/set?") {
        if method != b"POST" {
            send(socket, b"HTTP/1.1 405 Method Not Allowed\r\nAllow: POST\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await
        } else if api::set(query).is_none() {
            send(
                socket,
                b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await
        } else {
            json(socket, chunk, |t| api::state(t)).await
        }
    } else if let Some(address) = portal {
        let mut head = [0u8; 128];
        let mut text = Text::new(&mut head);
        let _ = write!(
            text,
            "HTTP/1.1 302 Found\r\nLocation: http://{}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            address
        );
        send(socket, text.bytes()).await
    } else {
        send(
            socket,
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await
    }
}

/// The value of header `name` in `request`.
fn header<'a>(request: &'a [u8], name: &str) -> Option<&'a str> {
    request.split(|&b| b == b'\n').skip(1).find_map(|line| {
        let (key, value) = core::str::from_utf8(line).ok()?.split_once(':')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

/// The event stream, until the client goes: the state whenever it changes,
/// the console output from offset `from` (or the oldest kept) on.
async fn events(
    socket: &mut TcpSocket<'_>,
    chunk: &mut [u8],
    mut from: u64,
) -> Result<(), embassy_net::tcp::Error> {
    send(socket, b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n").await?;
    let mut sent_state = None;
    let mut sent_at = Instant::now();
    loop {
        let mut text = Text::new(chunk);
        let state = text
            .write_str("event: state\ndata: ")
            .and_then(|_| api::state(&mut text))
            .and_then(|_| text.write_str("\n\n"));
        let hash = fnv(text.bytes());
        if state.is_ok() && sent_state != Some(hash) {
            send(socket, text.bytes()).await?;
            sent_state = Some(hash);
            sent_at = Instant::now();
        }

        let (mut at, end) = console::span(from);
        if at < end {
            let mut head = [0u8; 80];
            let mut text = Text::new(&mut head);
            let _ = write!(
                text,
                "event: log\nid: {}\ndata: {{\"from\":{},\"log\":\"",
                end, at
            );
            send(socket, text.bytes()).await?;
            while at < end {
                let (raw, escaped) = chunk.split_at_mut(RAW);
                let n = console::read(at, &mut raw[..RAW.min((end - at) as usize)]);
                if n == 0 {
                    // Overwritten meanwhile: what is left is gone.
                    break;
                }
                let m = escape(&raw[..n], escaped);
                send(socket, &escaped[..m]).await?;
                at += n as u64;
            }
            send(socket, b"\"}\n\n").await?;
            from = end;
            sent_at = Instant::now();
        }

        if sent_at.elapsed() >= KEEPALIVE {
            send(socket, b":\n\n").await?;
            sent_at = Instant::now();
        }
        Timer::after(TICK).await;
    }
}

/// FNV-1a: tells whether the state changed since it was last sent.
fn fnv(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |h, &b| {
        (h ^ b as u32).wrapping_mul(0x0100_0193)
    })
}

/// Writes `raw` into `out` as the inside of a JSON string; returns how many
/// bytes that took (at most 6 per byte).
fn escape(raw: &[u8], out: &mut [u8]) -> usize {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut n = 0;
    for &b in raw {
        let unicode = [
            b'\\',
            b'u',
            b'0',
            b'0',
            HEX[(b >> 4) as usize],
            HEX[(b & 15) as usize],
        ];
        let e: &[u8] = match b {
            b'"' => b"\\\"",
            b'\\' => b"\\\\",
            b'\n' => b"\\n",
            b'\r' => b"\\r",
            b'\t' => b"\\t",
            0..0x20 | 0x7f => &unicode,
            _ => core::slice::from_ref(&b),
        };
        out[n..n + e.len()].copy_from_slice(e);
        n += e.len();
    }
    n
}

async fn send(socket: &mut TcpSocket<'_>, mut bytes: &[u8]) -> Result<(), embassy_net::tcp::Error> {
    while !bytes.is_empty() {
        let n = socket.write(bytes).await?;
        if n == 0 {
            return Err(embassy_net::tcp::Error::ConnectionReset);
        }
        bytes = &bytes[n..];
    }
    Ok(())
}

/// Answers with the JSON `write` puts into `buf`.
async fn json(
    socket: &mut TcpSocket<'_>,
    buf: &mut [u8],
    write: impl FnOnce(&mut Text) -> core::fmt::Result,
) -> Result<(), embassy_net::tcp::Error> {
    let mut body = Text::new(buf);
    if write(&mut body).is_err() {
        return send(
            socket,
            b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
    }
    let mut head = [0u8; 160];
    let mut header = Text::new(&mut head);
    let _ = core::fmt::write(
        &mut header,
        format_args!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nCache-Control: no-store\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.bytes().len()
        ),
    );
    send(socket, header.bytes()).await?;
    send(socket, body.bytes()).await
}

/// Text formatted in place into a buffer; too long is an error.
pub(super) struct Text<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> Text<'a> {
    pub(super) fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl core::fmt::Write for Text<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let end = self.len + s.len();
        self.buf
            .get_mut(self.len..end)
            .ok_or(core::fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}
