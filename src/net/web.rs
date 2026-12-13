//! A small web server on port 80, on both networks: `/` the control page
//! (over the API in [`super::api`]), `/console` a page that shows the
//! console live, `/log?from=<offset>` the console output since that offset
//! (the next one in the `X-Next` header).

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
/// Output sent per write; `/log` streams in pieces of this size, and the
/// API's answers are written into it.
const CHUNK: usize = 512;

const CONTROL_PAGE: &str = include_str!("pages/control.html");
const CONSOLE_PAGE: &str = include_str!("pages/console.html");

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
        page(socket, CONTROL_PAGE).await
    } else if path == "/console" {
        page(socket, CONSOLE_PAGE).await
    } else if path == "/options" {
        json(socket, chunk, |t| api::options(t)).await
    } else if path == "/state" {
        json(socket, chunk, |t| api::state(t)).await
    } else if let Some(query) = path.strip_prefix("/set?") {
        if method != b"POST" {
            send(socket, b"HTTP/1.1 405 Method Not Allowed\r\nAllow: POST\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await
        } else if api::set(query).is_none() {
            send(socket, b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await
        } else {
            json(socket, chunk, |t| api::state(t)).await
        }
    } else if let Some(from) = path.strip_prefix("/log?from=") {
        let from = from.parse().unwrap_or(0);
        // Up to the end as it is now: later lines come with the next poll.
        let (mut at, end) = console::span(from);
        let mut buf = [0u8; 256];
        let mut header = Text::new(&mut buf);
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

async fn page(socket: &mut TcpSocket<'_>, html: &str) -> Result<(), embassy_net::tcp::Error> {
    send(socket, b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n").await?;
    send(socket, html.as_bytes()).await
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
