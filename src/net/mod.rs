//! Audio adapter and network: WiFi and an AudioSync receiver. With a known network in
//! range the board joins it (station, DHCP); without one it opens its own
//! open access point [`AP_SSID`] at [`AP_ADDRESS`], with a DHCP server, so a
//! phone or laptop can join and stream to it. Packets from either side land
//! in [`AUDIO`], which both cores read through [`NetAudio`]. On both
//! networks the board is also `lenia.local` ([`mdns`]) and serves its controls
//! and console on port 80 ([`web`]). On the access point that page is a
//! captive portal, the network's sign-in: [`dns`] answers every name with
//! [`AP_ADDRESS`] and the web server redirects whatever else is asked for
//! to the page. WiFi setup follows `mario-clock-rs`.

mod api;
mod dns;
mod mdns;
mod web;

use core::cell::Cell;
use core::fmt::Write;
use core::net::Ipv4Addr;

use crate::console::println;
use edge_dhcp::server::{Server, ServerOptions};
use edge_dhcp::{Options, Packet};
use embassy_executor::Spawner;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{
    Config, DhcpConfig, Ipv4Address, Ipv4Cidr, Runner, Stack, StackResources, StaticConfigV4,
};
use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use esp_hal::peripherals::WIFI;
use esp_radio::wifi::{
    self, AuthenticationMethodConfig, ControllerConfig, Interface, WifiController,
    ap::{AccessPointConfig, EventInfo},
    sta::StationConfig,
};
use static_cell::StaticCell;

use crate::life::audio::{self, Audio};
use crate::life::ports::AudioIn;

/// The latest audio, shared by both cores.
static AUDIO: Mutex<CriticalSectionRawMutex, Cell<Audio>> = Mutex::new(Cell::new(Audio::SILENT));

/// The audio received over the network, as the core takes it.
pub(crate) struct NetAudio;

impl AudioIn for NetAudio {
    /// None while the web page has audio switched off: both cores then run
    /// as in silence.
    fn audio(&self, now_ms: u64) -> Option<Audio> {
        if !crate::control::settings().audio {
            return None;
        }
        live(now_ms)
    }
}

/// The audio coming in now, switched off or not.
fn live(now_ms: u64) -> Option<Audio> {
    AUDIO.lock(|a| a.get()).live(now_ms).copied()
}

/// The board's name: `lenia.local`, and to the router's DHCP server.
const HOSTNAME: &str = "lenia";
/// The board's own network, open (no password), when no known one is there.
const AP_SSID: &str = HOSTNAME;
const AP_ADDRESS: Ipv4Addr = Ipv4Addr::new(192, 168, 4, 1);

/// Delay before retrying a failed association attempt.
const RECONNECT_DELAY: Duration = Duration::from_secs(5);
/// How long one association attempt may take, and how many in a row may
/// fail before the access point opens.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_TRIES: u32 = 3;
/// With the access point open and nobody on it for this long, look for the
/// known network again.
const AP_IDLE: Duration = Duration::from_secs(120);

/// Sockets per network: DHCP, DNS, audio, mDNS and the web server's.
const SOCKETS: usize = 4 + web::SOCKETS;

/// Starts WiFi, the audio receiver, mDNS and the web server in the background. Without credentials
/// (`wifi.env` at build time) the board only ever runs its access point.
pub(crate) fn start(wifi: WIFI<'static>, seed: u64, spawner: Spawner) {
    let station = match (option_env!("WIFI_SSID"), option_env!("WIFI_PSK")) {
        (Some(ssid), Some(psk)) => Some((
            ssid,
            StationConfig::default()
                .with_ssid(ssid.try_into().expect("invalid WIFI_SSID"))
                .with_authentication(AuthenticationMethodConfig::Wpa2Personal(
                    psk.try_into().expect("invalid WIFI_PSK"),
                )),
        )),
        _ => None,
    };
    let controller = match WifiController::new(wifi, ControllerConfig::default()) {
        Ok(c) => c,
        Err(e) => {
            println!("net: cannot create WiFi controller: {:?}", e);
            return;
        }
    };

    let mut dhcp = DhcpConfig::default();
    dhcp.hostname = Some(HOSTNAME.try_into().expect("valid HOSTNAME"));
    static STATION: StaticCell<StackResources<SOCKETS>> = StaticCell::new();
    let (station_stack, station_runner) = embassy_net::new(
        Interface::station(),
        Config::dhcpv4(dhcp),
        STATION.init(StackResources::new()),
        seed,
    );
    static ACCESS_POINT: StaticCell<StackResources<SOCKETS>> = StaticCell::new();
    let (ap_stack, ap_runner) = embassy_net::new(
        Interface::access_point(),
        Config::ipv4_static(StaticConfigV4 {
            address: Ipv4Cidr::new(AP_ADDRESS, 24),
            gateway: Some(AP_ADDRESS),
            dns_servers: Default::default(),
        }),
        ACCESS_POINT.init(StackResources::new()),
        !seed,
    );
    spawner.spawn(connection(controller, station).unwrap());
    spawner.spawn(net_task(station_runner).unwrap());
    spawner.spawn(net_task(ap_runner).unwrap());
    spawner.spawn(audio_task(station_stack).unwrap());
    spawner.spawn(audio_task(ap_stack).unwrap());
    spawner.spawn(dhcp_task(ap_stack).unwrap());
    spawner.spawn(dns::dns_task(ap_stack, AP_ADDRESS).unwrap());
    for (stack, portal) in [(station_stack, None), (ap_stack, Some(AP_ADDRESS))] {
        spawner.spawn(mdns::mdns_task(stack).unwrap());
        for _ in 0..web::SOCKETS {
            spawner.spawn(web::web_task(stack, portal).unwrap());
        }
    }
}

#[embassy_executor::task(pool_size = 2)]
async fn net_task(mut runner: Runner<'static, Interface>) {
    runner.run().await
}

/// Keeps the board reachable: joined to the known network, reconnecting
/// whenever it drops us, or else running the access point.
#[embassy_executor::task]
async fn connection(
    mut controller: WifiController<'static>,
    station: Option<(&'static str, StationConfig)>,
) {
    loop {
        if let Some((ssid, config)) = &station {
            join(&mut controller, ssid, config).await;
        }
        serve(&mut controller, station.is_some()).await;
    }
}

/// Stays on the known network until [`CONNECT_TRIES`] attempts in a row
/// fail.
async fn join(controller: &mut WifiController<'static>, ssid: &str, config: &StationConfig) {
    if let Err(e) = controller.set_config(&wifi::Config::Station(config.clone())) {
        println!("net: cannot set up station: {:?}", e);
        return;
    }
    let mut tries = 0;
    while tries < CONNECT_TRIES {
        println!("net: connecting to {}", ssid);
        match with_timeout(CONNECT_TIMEOUT, controller.connect_async()).await {
            Ok(Ok(_)) => {
                println!("net: associated");
                tries = 0;
                if let Err(e) = controller.wait_for_disconnect_async().await {
                    println!("net: {:?}", e);
                }
                println!("net: disconnected, reconnecting");
                continue;
            }
            Ok(Err(e)) => println!("net: cannot connect: {:?}", e),
            Err(_) => println!("net: connecting timed out"),
        }
        tries += 1;
        Timer::after(RECONNECT_DELAY).await;
    }
}

/// Runs the access point. With a network to go back to (`retry`), returns
/// once nobody has been on it for [`AP_IDLE`].
async fn serve(controller: &mut WifiController<'static>, retry: bool) {
    let config = AccessPointConfig::default()
        .with_ssid(AP_SSID.try_into().expect("valid AP_SSID"))
        .with_max_connections(4);
    if let Err(e) = controller.set_config(&wifi::Config::AccessPoint(config)) {
        println!("net: cannot open access point: {:?}", e);
        Timer::after(RECONNECT_DELAY).await;
        return;
    }
    println!("net: access point \"{}\" open at {}", AP_SSID, AP_ADDRESS);
    let mut clients = 0u32;
    loop {
        let event = controller.wait_for_access_point_connected_event_async();
        let event = if clients == 0 && retry {
            match with_timeout(AP_IDLE, event).await {
                Ok(event) => event,
                Err(_) => return,
            }
        } else {
            event.await
        };
        match event {
            Ok(EventInfo::Connected(_)) => clients += 1,
            Ok(EventInfo::Disconnected(_)) => clients = clients.saturating_sub(1),
            Err(e) => println!("net: {:?}", e),
        }
        println!("net: {} on the access point", clients);
    }
}

/// Hands addresses to whoever joins the access point: without one a phone
/// drops the network again. With it go the board as DNS server and the
/// page as the captive portal (RFC 8910), for clients that ask.
#[embassy_executor::task]
async fn dhcp_task(stack: Stack<'static>) {
    let mut rx_meta = [PacketMetadata::EMPTY; 2];
    let mut rx_buf = [0u8; 1024];
    let mut tx_meta = [PacketMetadata::EMPTY; 2];
    let mut tx_buf = [0u8; 1024];
    let mut socket = UdpSocket::new(stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);
    socket.bind(67).expect("bind DHCP port");

    let mut server = Server::<_, 8>::new(|| Instant::now().as_secs(), AP_ADDRESS);
    let mut gateway = [AP_ADDRESS];
    let dns = [AP_ADDRESS];
    let mut url = [0u8; 32];
    let mut portal = web::Text::new(&mut url);
    let _ = write!(portal, "http://{}/", AP_ADDRESS);
    let mut options = ServerOptions::new(AP_ADDRESS, Some(&mut gateway));
    options.dns = &dns;
    options.captive_url = core::str::from_utf8(portal.bytes()).ok();
    let mut buf = [0u8; 576];
    let mut out = [0u8; 576];
    loop {
        let Ok((n, _)) = socket.recv_from(&mut buf).await else {
            continue;
        };
        let Ok(request) = Packet::decode(&buf[..n]) else {
            continue;
        };
        let mut reply_options = Options::buf();
        let Some(reply) = server.handle_request(&mut reply_options, &options, &request) else {
            continue;
        };
        // Broadcast: the client has no address yet.
        if let Ok(bytes) = reply.encode(&mut out)
            && let Err(e) = socket.send_to(bytes, (Ipv4Address::BROADCAST, 68)).await
        {
            println!("net: cannot answer DHCP: {:?}", e);
        }
    }
}

/// Receives AudioSync packets (multicast and broadcast) into [`AUDIO`].
#[embassy_executor::task(pool_size = 2)]
async fn audio_task(stack: Stack<'static>) {
    stack.wait_config_up().await;
    if let Some(c) = stack.config_v4() {
        println!("net: address {}", c.address);
    }
    let [a, b, c, d] = audio::GROUP;
    if let Err(e) = stack.join_multicast_group(Ipv4Address::new(a, b, c, d)) {
        // Senders also broadcast, so this still works.
        println!("net: cannot join multicast group: {:?}", e);
    }

    let mut rx_meta = [PacketMetadata::EMPTY; 4];
    let mut rx_buf = [0u8; 512];
    let mut tx_meta = [PacketMetadata::EMPTY; 1];
    let mut tx_buf = [0u8; 64];
    let mut socket = UdpSocket::new(stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);
    socket.bind(audio::PORT).expect("bind audio port");
    println!("net: listening for audio on port {}", audio::PORT);

    let mut buf = [0u8; 64];
    let mut packets = 0u32;
    let mut last_report = Instant::now();
    loop {
        let Ok((n, _)) = socket.recv_from(&mut buf).await else {
            continue;
        };
        let now = Instant::now().as_millis();
        if AUDIO.lock(|cell| {
            let mut au = cell.get();
            let ok = au.update(&buf[..n], now);
            cell.set(au);
            ok
        }) {
            packets += 1;
        }
        if last_report.elapsed() >= Duration::from_secs(10) {
            let au = AUDIO.lock(|cell| cell.get());
            println!(
                "audio: {} packets/s, level {}, bass {}, {} beats",
                packets / 10,
                au.level,
                au.bass,
                au.beats
            );
            packets = 0;
            last_report = Instant::now();
        }
    }
}
