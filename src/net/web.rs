//! A small web server on port 80, on both networks: `/` the page with the
//! controls and the console, over the API in [`super::api`]. The page polls
//! `/state?from=<offset>`: the controls' state and the console output since
//! that offset (`log`, starting at `from`, up to `next`).

use core::fmt::Write;

use embassy_net::Stack;
use embassy_net::tcp::TcpSocket;
use embassy_time::Duration;

use super::api;
use crate::console;

pub(super) const PORT: u16 = 80;
/// Connections each network takes at once: the page polling while the
/// browser asks for something else (its icon).
pub(super) const SOCKETS: usize = 2;

/// How long a client may take before it is dropped.
const TIMEOUT: Duration = Duration::from_secs(10);
/// The buffer the API's answers are written into, and the console output
/// escaped on its way out.
const CHUNK: usize = 512;
/// Console bytes escaped at a time: at most 6 bytes each escaped, so they
/// fit in the rest of the buffer.
const RAW: usize = 64;

const PAGE: &str = include_str!("pages/index.html");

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
    let mut words = line.split(|&b| b == b' ');
    let method = words.next().unwrap_or(&[]);
    let path = core::str::from_utf8(words.next().unwrap_or(&[])).unwrap_or("");

    if path == "/" {
        send(socket, b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n").await?;
        send(socket, PAGE.as_bytes()).await
    } else if path == "/options" {
        json(socket, chunk, |t| api::options(t)).await
    } else if path == "/state" || path.starts_with("/state?") {
        let from = path.strip_prefix("/state?from=").and_then(|f| f.parse().ok()).unwrap_or(0);
        state(socket, chunk, from).await
    } else if let Some(query) = path.strip_prefix("/set?") {
        if method != b"POST" {
            send(socket, b"HTTP/1.1 405 Method Not Allowed\r\nAllow: POST\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await
        } else if api::set(query).is_none() {
            send(socket, b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await
        } else {
            json(socket, chunk, |t| {
                t.write_str("{")?;
                api::state(t)?;
                t.write_str("}")
            })
            .await
        }
    } else {
        send(socket, b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await
    }
}

/// The controls' state and the console output from offset `from` (or the
/// oldest kept) up to now, streamed: the length isn't known up front, so
/// the answer ends with the connection.
async fn state(socket: &mut TcpSocket<'_>, chunk: &mut [u8], from: u64) -> Result<(), embassy_net::tcp::Error> {
    let (mut at, end) = console::span(from);
    let mut head = [0u8; 384];
    let mut text = Text::new(&mut head);
    let written = text.write_str(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nCache-Control: no-store\r\n\
         Connection: close\r\n\r\n{",
    );
    if written.and_then(|_| api::state(&mut text)).and_then(|_| write!(text, ",\"from\":{},\"log\":\"", at)).is_err() {
        return send(socket, b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
    }
    send(socket, text.bytes()).await?;
    while at < end {
        let (raw, escaped) = chunk.split_at_mut(RAW);
        let n = console::read(at, &mut raw[..RAW.min((end - at) as usize)]);
        if n == 0 {
            // Overwritten meanwhile: stop here, `next` says where.
            break;
        }
        let m = escape(&raw[..n], escaped);
        send(socket, &escaped[..m]).await?;
        at += n as u64;
    }
    let mut tail = [0u8; 40];
    let mut text = Text::new(&mut tail);
    let _ = write!(text, "\",\"next\":{}}}", at);
    send(socket, text.bytes()).await
}

/// Writes `raw` into `out` as the inside of a JSON string; returns how many
/// bytes that took (at most 6 per byte).
fn escape(raw: &[u8], out: &mut [u8]) -> usize {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut n = 0;
    for &b in raw {
        let unicode = [b'\\', b'u', b'0', b'0', HEX[(b >> 4) as usize], HEX[(b & 15) as usize]];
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
        return send(socket, b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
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
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }

    fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl core::fmt::Write for Text<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let end = self.len + s.len();
        self.buf.get_mut(self.len..end).ok_or(core::fmt::Error)?.copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}
