//! mDNS responder: the board answers as `lenia.local` and announces its web
//! page as an `_http._tcp` service, on either network. edge-mdns builds the
//! answers; the socket is embassy-net's.

use core::net::{Ipv4Addr, Ipv6Addr};

use edge_mdns::domain::base::Ttl;
use edge_mdns::host::{Host, Service, ServiceAnswers};
use edge_mdns::{HostAnswersMdnsHandler, MdnsHandler, MdnsRequest, MdnsResponse};
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Ipv4Address, Stack};
use embassy_time::{Duration, with_timeout};

use super::{HOSTNAME, web};
use crate::console::println;

const GROUP: Ipv4Address = Ipv4Address::new(224, 0, 0, 251);
const PORT: u16 = 5353;
/// How long other devices keep our answers.
const TTL: Duration = Duration::from_secs(120);
/// How often to check whether the address changed, to announce the new one.
const CHECK: Duration = Duration::from_secs(5);

#[embassy_executor::task(pool_size = 2)]
pub(super) async fn mdns_task(stack: Stack<'static>) {
    stack.wait_config_up().await;
    if let Err(e) = stack.join_multicast_group(GROUP) {
        println!("mdns: cannot join multicast group: {:?}", e);
        return;
    }
    let mut rx_meta = [PacketMetadata::EMPTY; 2];
    let mut rx_buf = [0u8; 1024];
    let mut tx_meta = [PacketMetadata::EMPTY; 2];
    let mut tx_buf = [0u8; 1024];
    let mut socket = UdpSocket::new(stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);
    socket.bind(PORT).expect("bind mDNS port");
    // Receivers may drop answers that crossed a router (RFC 6762, 11).
    socket.set_hop_limit(Some(255));

    let mut request = [0u8; 512];
    let mut reply = [0u8; 512];
    let mut announced = Ipv4Addr::UNSPECIFIED;
    loop {
        let address = stack
            .config_v4()
            .map_or(Ipv4Addr::UNSPECIFIED, |c| c.address.address());
        let host = Host {
            hostname: HOSTNAME,
            ipv4: address,
            ipv6: Ipv6Addr::UNSPECIFIED,
            ttl: Ttl::from_secs(TTL.as_secs() as u32),
        };
        let service = Service {
            name: HOSTNAME,
            priority: 0,
            weight: 0,
            service: "_http",
            protocol: "_tcp",
            port: web::PORT,
            service_subtypes: &[],
            txt_kvs: &[],
        };
        let mut handler = HostAnswersMdnsHandler::new(ServiceAnswers::new(&host, &service));

        if address != announced && !address.is_unspecified() {
            if let Ok(MdnsResponse::Reply { data, .. }) =
                handler.handle(MdnsRequest::None, &mut reply)
            {
                let _ = socket.send_to(data, (GROUP, PORT)).await;
                println!("mdns: {}.local at {}", HOSTNAME, address);
            }
            announced = address;
        }

        let Ok(Ok((n, meta))) = with_timeout(CHECK, socket.recv_from(&mut request)).await else {
            continue;
        };
        let legacy = meta.endpoint.port != PORT;
        let query = MdnsRequest::Request {
            legacy,
            multicast: true,
            data: &request[..n],
        };
        let Ok(MdnsResponse::Reply { data, .. }) = handler.handle(query, &mut reply) else {
            continue;
        };
        // A one-shot query (not from the mDNS port) gets its answer directly.
        if legacy {
            let _ = socket.send_to(data, meta.endpoint).await;
        } else {
            let _ = socket.send_to(data, (GROUP, PORT)).await;
        }
    }
}
