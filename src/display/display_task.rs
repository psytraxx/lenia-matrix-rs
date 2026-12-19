use crate::console::println;
use embassy_executor::task;
use embassy_time::{Instant, Timer};
use esp_hal::system::Cpu;
use static_cell::ConstStaticCell;

use crate::control;
use crate::life::ports::Canvas;
use crate::life::render::{Renderer, Snapshot};
use crate::life::show::Show;
use crate::net::NetAudio;
use crate::{FBType, FrameBufferExchange, RENDER_US, SnapshotExchange, step_period_us};
use core::sync::atomic::Ordering;

/// Renders the latest two simulation snapshots, blended by how far we are
/// into the current step, so motion is as smooth as the panel's frame rate
/// rather than the step rate.
#[task]
pub(crate) async fn display_task(
    rx: &'static FrameBufferExchange,
    tx: &'static FrameBufferExchange,
    mut fb: &'static mut FBType,
    fresh: &'static SnapshotExchange,
    recycle: &'static SnapshotExchange,
) {
    println!(
        "Starting display_task() on core {}",
        Cpu::current() as usize
    );

    static PREV: ConstStaticCell<Snapshot> = ConstStaticCell::new(Snapshot::EMPTY);
    static CUR: ConstStaticCell<Snapshot> = ConstStaticCell::new(Snapshot::EMPTY);
    let mut prev = PREV.take();
    let mut cur = CUR.take();
    static RENDERER: ConstStaticCell<Renderer> = ConstStaticCell::new(Renderer::EMPTY);
    let mut show = Show::new(
        RENDERER.take(),
        FBType::PROFILE,
        esp_hal::rng::Rng::new().random(),
    );
    println!("look: {:?}", show.look());
    control::publish(show.look());
    let mut since = Instant::now();
    let mut level = 0;

    loop {
        let settings = control::settings();
        let now_ms = Instant::now().as_millis();
        // Frozen: the last frame stays up, drawn anew only to dim it. The
        // simulation waits for its buffer meanwhile.
        if settings.frozen && settings.level(now_ms) == level {
            Timer::after_millis(10).await;
            continue;
        }
        level = settings.level(now_ms);
        // Polled, not awaited: the simulation runs on the other core.
        if let Some(new) = fresh.try_take() {
            recycle.signal(prev);
            prev = cur;
            cur = new;
            since = Instant::now();
        }
        let t = (since.elapsed().as_micros() * 256 / step_period_us()).min(256) as u32;
        let t0 = Instant::now();
        show.control(settings.controls(now_ms));
        // The OE window dims, so every bit plane's levels stay usable.
        fb.set_brightness(level);
        if let Some(look) = show.frame(prev, cur, t, now_ms, &NetAudio, fb) {
            println!("look: {:?}", look);
            control::publish(look);
        }
        RENDER_US.store(t0.elapsed().as_micros() as u32, Ordering::Relaxed);
        tx.signal(fb);
        fb = rx.wait().await;
    }
}
