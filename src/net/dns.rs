//! The access point's captive portal, DNS half: every name is the board.
//! A phone joining the network looks up its connectivity check
//! (`connectivitycheck.gstatic.com`, `captive.apple.com`, …), reaches our
//! web server instead, gets redirected to the page ([`super::web`]) and
//! offers it as the network's sign-in.

use core::net::Ipv4Addr;

use embassy_net::Stack;
use embassy_net::udp::{PacketMetadata, UdpSocket};

use crate::console::println;

const PORT: u16 = 53;
/// How long a client may keep an answer: short, so names work again soon
/// after it moves to a real network.
const TTL: u32 = 10;
/// DNS header length; the question follows it.
const HEADER: usize = 12;

#[embassy_executor::task]
pub(super) async fn dns_task(stack: Stack<'static>, address: Ipv4Addr) {
    let mut rx_meta = [PacketMetadata::EMPTY; 4];
    let mut rx_buf = [0u8; 1024];
    let mut tx_meta = [PacketMetadata::EMPTY; 4];
    let mut tx_buf = [0u8; 1024];
    let mut socket = UdpSocket::new(stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);
    socket.bind(PORT).expect("bind DNS port");

    let mut buf = [0u8; 512];
    loop {
        let Ok((n, peer)) = socket.recv_from(&mut buf).await else {
            continue;
        };
        if let Some(len) = reply(&mut buf, n, address)
            && let Err(e) = socket.send_to(&buf[..len], peer).await
        {
            println!("net: cannot answer DNS: {:?}", e);
        }
    }
}

/// Turns the query in `buf[..n]` into its answer in place: `address` for a
/// name's IPv4 address, no records for anything else (IPv6 included, so the
/// client falls back to IPv4). Returns the answer's length, or None for
/// what isn't a plain one-question query.
fn reply(buf: &mut [u8], n: usize, address: Ipv4Addr) -> Option<usize> {
    let query = buf.get(..n).filter(|q| q.len() >= HEADER)?;
    let flags = u16::from_be_bytes([query[2], query[3]]);
    let opcode = (flags >> 11) & 0xf;
    if flags & 0x8000 != 0 || opcode != 0 || query[4..6] != [0, 1] {
        return None;
    }
    // The question: its name as labels up to the empty one, then type and class.
    let mut at = HEADER;
    loop {
        match *query.get(at)? {
            0 => break,
            len @ 1..0x40 => at += 1 + len as usize,
            _ => return None,
        }
    }
    let end = at + 5;
    let question = query.get(at + 1..end)?;
    let a = question == [0, 1, 0, 1];

    // Answer, authoritative, recursion desired copied, recursion available.
    let [hi, lo] = (0x8480 | (flags & 0x0100)).to_be_bytes();
    let header = [hi, lo, 0, 1, 0, a as u8, 0, 0, 0, 0];
    buf[2..HEADER].copy_from_slice(&header);
    if !a {
        return Some(end);
    }
    let [t0, t1, t2, t3] = TTL.to_be_bytes();
    let answer = [0xc0, HEADER as u8, 0, 1, 0, 1, t0, t1, t2, t3, 0, 4];
    let len = end + answer.len() + 4;
    buf.get_mut(end..end + answer.len())?
        .copy_from_slice(&answer);
    buf.get_mut(end + answer.len()..len)?
        .copy_from_slice(&address.octets());
    Some(len)
}
