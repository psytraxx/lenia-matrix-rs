//! A small web server on port 80, on both networks: `/` is a page that shows
//! the console live, `/log?from=<offset>` the console output since that
//! offset (the next one in the `X-Next` header).

use embassy_net::Stack;
use embassy_net::tcp::TcpSocket;
use embassy_time::{Duration, Timer};

use crate::console;

pub(super) const PORT: u16 = 80;
/// Connections each network takes at once: the page polling while the
/// browser asks for something else (its icon).
pub(super) const SOCKETS: usize = 2;

/// How long a client may take before it is dropped.
const TIMEOUT: Duration = Duration::from_secs(10);
/// Output sent per write; `/log` streams in pieces of this size.
const CHUNK: usize = 512;

const PAGE: &str = r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>lenia</title>
<style>
body{margin:0;background:#111;color:#ccc;font:13px/1.4 ui-monospace,monospace}
pre{margin:0;padding:8px;white-space:pre-wrap;word-break:break-all}
#off{position:fixed;top:6px;right:8px;color:#e55;display:none}
</style></head>
<body><div id="off">offline</div><pre id="log"></pre><script>
const log = document.getElementById('log'), off = document.getElementById('off');
let from = 0;
async function poll() {
  try {
    const r = await fetch('/log?from=' + from);
    const text = await r.text();
    const start = Number(r.headers.get('X-From'));
    if (from && start > from) log.textContent += '--- skipped ---\n';
    if (start < from) log.textContent += '--- board restarted ---\n';
    from = Number(r.headers.get('X-Next'));
    off.style.display = 'none';
    if (text) {
      const bottom = innerHeight + scrollY >= document.body.scrollHeight - 8;
      log.textContent = (log.textContent + text).slice(-200000);
      if (bottom) scrollTo(0, document.body.scrollHeight);
    }
  } catch (e) {
    off.style.display = 'block';
  }
  setTimeout(poll, 1000);
}
poll();
</script></body></html>
"#;

/// Answers one connection at a time; [`SOCKETS`] of these run per network.
#[embassy_executor::task(pool_size = 4)]
pub(super) async fn web_task(stack: Stack<'static>) {
    let mut rx = [0u8; 1024];
    let mut tx = [0u8; 1024];
    let mut request = [0u8; 512];
    let mut chunk = [0u8; CHUNK];
    loop {
        let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
        socket.set_timeout(Some(TIMEOUT));
        if socket.accept(PORT).await.is_ok() {
            let _ = answer(&mut socket, &mut request, &mut chunk).await;
            let _ = socket.flush().await;
            socket.close();
            // Let the client read the end before the socket is reused.
            Timer::after(Duration::from_millis(50)).await;
        }
        socket.abort();
        let _ = socket.flush().await;
    }
}

async fn answer(
    socket: &mut TcpSocket<'_>,
    request: &mut [u8],
    chunk: &mut [u8],
) -> Result<(), embassy_net::tcp::Error> {
    // Only the request line matters.
    let mut len = 0;
    while !request[..len].contains(&b'\n') && len < request.len() {
        match socket.read(&mut request[len..]).await? {
            0 => return Ok(()),
            n => len += n,
        }
    }
    let line = request[..len].split(|&b| b == b'\n').next().unwrap_or(&[]);
    let path = line.split(|&b| b == b' ').nth(1).unwrap_or(&[]);

    if path == b"/" {
        send(socket, b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n").await?;
        send(socket, PAGE.as_bytes()).await
    } else if let Some(from) = path.strip_prefix(b"/log?from=") {
        let from = core::str::from_utf8(from).ok().and_then(|f| f.parse().ok()).unwrap_or(0);
        // Up to the end as it is now: later lines come with the next poll.
        let (mut at, end) = console::span(from);
        let mut header = Header::new();
        let _ = core::fmt::write(
            &mut header,
            format_args!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\n\
                 Cache-Control: no-store\r\nX-From: {}\r\nX-Next: {}\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                at,
                end,
                end - at
            ),
        );
        send(socket, header.bytes()).await?;
        while at < end {
            let want = chunk.len().min((end - at) as usize);
            let n = console::read(at, &mut chunk[..want]);
            if n == 0 {
                // Overwritten while it was being sent: the length no longer
                // holds, so end the connection.
                break;
            }
            send(socket, &chunk[..n]).await?;
            at += n as u64;
        }
        Ok(())
    } else {
        send(socket, b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await
    }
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

/// The response header, formatted in place.
struct Header {
    buf: [u8; 256],
    len: usize,
}

impl Header {
    fn new() -> Self {
        Self { buf: [0; 256], len: 0 }
    }

    fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl core::fmt::Write for Header {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let end = self.len + s.len();
        self.buf.get_mut(self.len..end).ok_or(core::fmt::Error)?.copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}
