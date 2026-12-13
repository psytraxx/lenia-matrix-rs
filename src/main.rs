#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]

use core::sync::atomic::{AtomicU32, Ordering};
use display::{
    display_task::display_task,
    hub75_task::{Hub75Peripherals, hub75_task},
};
use embassy_executor::Spawner;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Instant, Ticker, Timer};
use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    gpio::Pin, interrupt::Priority, rng::Rng, system::Cpu, time::Rate, timer::timg::TimerGroup,
};
use esp_hub75::framebuffer::{bitplane::plain::frame::DmaFrameBuffer, compute_rows};
use esp_rtos::embassy::InterruptExecutor;
use static_cell::ConstStaticCell;

use console::println;

use life::ports::AudioIn;
use life::render::Snapshot;
use life::world::World;
use net::NetAudio;

mod console;
mod control;
mod display;
mod life;
mod net;

extern crate alloc;

// Default app-descriptor required by the esp-idf bootloader.
esp_bootloader_esp_idf::esp_app_desc!();

const ROWS: usize = 64;
const COLS: usize = 64;
/// Bit planes per colour channel: 64 levels, refined further by the
/// renderer's temporal dithering. Each extra plane halves the refresh rate.
const PLANES: usize = 6;
const NROWS: usize = compute_rows(ROWS);
/// HUB75 shift clock. 20 MHz at 6 planes gives ~155 Hz refresh. The S3's
/// LCD_CAM can only divide 160 MHz, so the next steps are 22.86, 26.67 and
/// 32 MHz: worth a try for 7 planes if the panel takes it without ghosting.
pub(crate) const PIXEL_CLOCK: Rate = Rate::from_mhz(20);
/// Panel brightness, 0 = dark, 255 = full, applied as the OE (on-time)
/// window so every bit plane's levels stay usable.
const BRIGHTNESS: u8 = 255;

type FBType = DmaFrameBuffer<NROWS, COLS, PLANES>;
type FrameBufferExchange = Signal<CriticalSectionRawMutex, &'static mut FBType>;
type SnapshotExchange = Signal<CriticalSectionRawMutex, &'static mut Snapshot>;

const REFRESH_HZ: u32 = esp_hub75::refresh_hz::<FBType>(PIXEL_CLOCK);

/// Length of one simulation step.
pub(crate) const fn step_period_us() -> u64 {
    1_000_000 / life::STEP_HZ as u64
}

macro_rules! mk_static {
    ($t:ty,$val:expr) => {{
        static STATIC_CELL: static_cell::StaticCell<$t> = static_cell::StaticCell::new();
        #[deny(unused_attributes)]
        let x = STATIC_CELL.uninit().write($val);
        x
    }};
}

/// Panel frames swapped per second (= render rate).
static REFRESH_RATE: AtomicU32 = AtomicU32::new(0);
/// Last measured render time per frame on core 1, in µs.
static RENDER_US: AtomicU32 = AtomicU32::new(0);

/// Steps the simulation at `STEP_HZ` on core 0 and hands each result to the
/// renderer on core 1.
#[embassy_executor::task]
async fn sim_task(
    world: &'static mut World,
    mut buf: &'static mut Snapshot,
    fresh: &'static SnapshotExchange,
    recycle: &'static SnapshotExchange,
) {
    println!("Starting sim_task() on core {}", Cpu::current() as usize);
    let mut ticker = Ticker::every(Duration::from_micros(step_period_us()));
    let (mut busy_us, mut max_us, mut snap_us, mut steps) = (0u64, 0u64, 0u64, 0u32);
    let mut last_report = Instant::now();
    let mut last_species = usize::MAX;
    loop {
        let t0 = Instant::now();
        world.step(NetAudio.audio(t0.as_millis()).as_ref());
        let t1 = Instant::now();
        world.snapshot(buf);
        let us = t0.elapsed().as_micros();
        snap_us += t1.elapsed().as_micros();
        busy_us += us;
        max_us = max_us.max(us);
        steps += 1;

        fresh.signal(buf);
        // Polled, not awaited: the renderer frees buffers from the other core.
        buf = loop {
            if let Some(b) = recycle.try_take() {
                break b;
            }
            Timer::after_micros(200).await;
        };

        if world.species() != last_species {
            last_species = world.species();
            let s = &life::species::SPECIES[last_species];
            println!("species: {} ({})", s.code, life::world::creature(s.code).name);
        }
        if last_report.elapsed() >= Duration::from_secs(10) {
            println!(
                "sim: {} steps, step avg {} us + snapshot {} us, max {} us ({}% of core 0); \
                 render {} us/frame, panel {} fps",
                steps,
                (busy_us - snap_us) / steps.max(1) as u64,
                snap_us / steps.max(1) as u64,
                max_us,
                busy_us * 100 / last_report.elapsed().as_micros().max(1),
                RENDER_US.load(Ordering::Relaxed),
                REFRESH_RATE.load(Ordering::Relaxed)
            );
            (busy_us, max_us, snap_us, steps) = (0, 0, 0, 0);
            last_report = Instant::now();
        }
        ticker.next().await;
    }
}

#[esp_rtos::main]
async fn main(spawner: Spawner) {
    console::init();
    // For the WiFi stack (as in mario-clock-rs), in the memory the ROM
    // bootloader frees.
    esp_alloc::heap_allocator!(#[unsafe(link_section = ".dram2_uninit")] size: 73744);

    // esp-hal defaults the S3 to 80 MHz; the simulation and renderer need
    // all 240.
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    let software_interrupt = peripherals.FROM_CPU_INTR2;

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0, peripherals.FROM_CPU_INTR0);

    println!(
        "display: {}x{} planes={} pclk={}MHz refresh={}Hz",
        ROWS,
        COLS,
        PLANES,
        PIXEL_CLOCK.as_mhz(),
        REFRESH_HZ
    );

    // Large state lives in statics, never on a task stack.
    static WORLD: ConstStaticCell<World> = ConstStaticCell::new(World::EMPTY);
    static SNAP: ConstStaticCell<Snapshot> = ConstStaticCell::new(Snapshot::EMPTY);
    static FRESH: SnapshotExchange = SnapshotExchange::new();
    static RECYCLE: SnapshotExchange = SnapshotExchange::new();
    let world = WORLD.take();
    world.start(Rng::new().random());

    static TX: FrameBufferExchange = FrameBufferExchange::new();
    static RX: FrameBufferExchange = FrameBufferExchange::new();
    static FB0: ConstStaticCell<FBType> = ConstStaticCell::new(FBType::new());
    static FB1: ConstStaticCell<FBType> = ConstStaticCell::new(FBType::new());
    let (fb0, fb1) = (FB0.take(), FB1.take());
    // Drawing leaves the OE window in place, so setting it once is enough.
    fb0.set_brightness(BRIGHTNESS);
    fb1.set_brightness(BRIGHTNESS);

    let hub75_peripherals = Hub75Peripherals {
        lcd_cam: peripherals.LCD_CAM,
        dma_channel: peripherals.DMA_CH0,
        red1: peripherals.GPIO2.degrade(),
        grn1: peripherals.GPIO6.degrade(),
        blu1: peripherals.GPIO10.degrade(),
        red2: peripherals.GPIO3.degrade(),
        grn2: peripherals.GPIO7.degrade(),
        blu2: peripherals.GPIO11.degrade(),
        addr0: peripherals.GPIO39.degrade(),
        addr1: peripherals.GPIO38.degrade(),
        addr2: peripherals.GPIO37.degrade(),
        addr3: peripherals.GPIO36.degrade(),
        addr4: peripherals.GPIO21.degrade(),
        blank: peripherals.GPIO35.degrade(),
        clock: peripherals.GPIO34.degrade(),
        latch: peripherals.GPIO33.degrade(),
    };

    // Core 1: hub75 (high priority) and the renderer (low priority).
    let cpu1_fnctn = {
        move || {
            use esp_rtos::embassy::Executor;
            let hp_executor = mk_static!(
                InterruptExecutor<2>,
                InterruptExecutor::new(software_interrupt)
            );
            let high_pri_spawner = hp_executor.start(Priority::Priority3);
            high_pri_spawner.spawn(hub75_task(hub75_peripherals, &RX, &TX, fb1).unwrap());

            let lp_executor = mk_static!(Executor, Executor::new());
            lp_executor.run(|spawner| {
                spawner.spawn(display_task(&TX, &RX, fb0, &FRESH, &RECYCLE).unwrap());
            });
        }
    };

    use esp_hal::system::Stack;
    // The renderer (with its feedback buffers) lives on this stack.
    const DISPLAY_STACK_SIZE: usize = 32768;
    let app_core_stack = mk_static!(Stack<DISPLAY_STACK_SIZE>, Stack::new());
    esp_rtos::start_second_core(
        peripherals.CPU_CTRL,
        peripherals.FROM_CPU_INTR1,
        app_core_stack,
        cpu1_fnctn,
    );

    // Core 0: the simulation, and WiFi with the audio receiver.
    spawner.spawn(sim_task(world, SNAP.take(), &FRESH, &RECYCLE).unwrap());
    let rng = Rng::new();
    net::start(peripherals.WIFI, (rng.random() as u64) << 32 | rng.random() as u64, spawner);
}
