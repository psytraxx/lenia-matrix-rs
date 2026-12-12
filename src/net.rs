//! Audio adapter: WiFi (station, DHCP) and an AudioSync receiver. Packets
//! from the LAN land in [`AUDIO`], which both cores read through
//! [`NetAudio`]. WiFi setup follows `mario-clock-rs`.

use core::cell::Cell;

use embassy_executor::Spawner;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Config, DhcpConfig, Ipv4Address, Runner, Stack, StackResources};
use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};
use embassy_time::{Duration, Instant, Timer};
use esp_hal::peripherals::WIFI;
use esp_println::println;
use esp_radio::wifi::{
    self, AuthenticationMethodConfig, ControllerConfig, Interface, WifiController,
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
    fn audio(&self, now_ms: u64) -> Option<Audio> {
        AUDIO.lock(|a| a.get()).live(now_ms).copied()
    }
}

/// Delay before retrying a failed association attempt.
const RECONNECT_DELAY: Duration = Duration::from_secs(5);

/// Starts WiFi and the audio receiver in the background, if the firmware
/// was built with credentials (`wifi.env`).
pub(crate) fn start(wifi: WIFI<'static>, seed: u64, spawner: Spawner) {
    let (Some(ssid), Some(psk)) = (option_env!("WIFI_SSID"), option_env!("WIFI_PSK")) else {
        println!("net: built without wifi.env, no audio");
        return;
    };
    let station = wifi::Config::Station(
        StationConfig::default()
            .with_ssid(ssid.try_into().expect("invalid WIFI_SSID"))
            .with_authentication(AuthenticationMethodConfig::Wpa2Personal(
                psk.try_into().expect("invalid WIFI_PSK"),
            )),
    );
    let controller =
        match WifiController::new(wifi, ControllerConfig::default().with_initial_config(station)) {
            Ok(c) => c,
            Err(e) => {
                println!("net: cannot create WiFi controller: {:?}", e);
                return;
            }
        };

    static RESOURCES: StaticCell<StackResources<3>> = StaticCell::new();
    let (stack, runner) = embassy_net::new(
        Interface::station(),
        Config::dhcpv4(DhcpConfig::default()),
        RESOURCES.init(StackResources::new()),
        seed,
    );
    spawner.spawn(connection(controller, ssid).unwrap());
    spawner.spawn(net_task(runner).unwrap());
    spawner.spawn(audio_task(stack).unwrap());
}

#[embassy_executor::task]
async fn net_task(mut runner: Runner<'static, Interface>) {
    runner.run().await
}

/// Keeps the station associated, reconnecting whenever the AP drops us.
#[embassy_executor::task]
async fn connection(mut controller: WifiController<'static>, ssid: &'static str) {
    loop {
        println!("net: connecting to {}", ssid);
        match controller.connect_async().await {
            Ok(_) => {
                println!("net: associated");
                if let Err(e) = controller.wait_for_disconnect_async().await {
                    println!("net: {:?}", e);
                    Timer::after(RECONNECT_DELAY).await;
                }
                println!("net: disconnected, reconnecting");
            }
            Err(e) => {
                println!("net: cannot connect: {:?}", e);
                Timer::after(RECONNECT_DELAY).await;
            }
        }
    }
}

/// Receives AudioSync packets (multicast and broadcast) into [`AUDIO`].
#[embassy_executor::task]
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
