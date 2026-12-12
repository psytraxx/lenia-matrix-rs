use embassy_executor::task;
use embassy_time::Instant;
use esp_hal::system::Cpu;
use esp_println::println;
use static_cell::ConstStaticCell;

use crate::life::effects::Director;
use crate::life::render::{Cues, Renderer, Snapshot};
use crate::{FBType, FrameBufferExchange, PLANES, RENDER_US, SnapshotExchange, step_period_us};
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
    println!("Starting display_task() on core {}", Cpu::current() as usize);

    static PREV: ConstStaticCell<Snapshot> = ConstStaticCell::new(Snapshot::EMPTY);
    static CUR: ConstStaticCell<Snapshot> = ConstStaticCell::new(Snapshot::EMPTY);
    let mut prev = PREV.take();
    let mut cur = CUR.take();
    let mut renderer = Renderer::new(PLANES as u32);
    let mut director = Director::new(esp_hal::rng::Rng::new().random());
    let mut combo = director.combo();
    println!("effects: {:?}", combo);
    let mut since = Instant::now();

    loop {
        // Polled, not awaited: the simulation runs on the other core.
        if let Some(new) = fresh.try_take() {
            recycle.signal(prev);
            prev = cur;
            cur = new;
            since = Instant::now();
        }
        let t = (since.elapsed().as_micros() * 256 / step_period_us()).min(256) as u32;
        let t0 = Instant::now();
        let now = t0.as_millis();
        let cues = Cues { now_ms: now, audio: crate::net::live_audio(now), mix: director.update(now) };
        if director.combo() != combo {
            combo = director.combo();
            println!("effects: {:?}", combo);
        }
        renderer.render(prev, cur, t, &cues, fb);
        RENDER_US.store(t0.elapsed().as_micros() as u32, Ordering::Relaxed);
        tx.signal(fb);
        fb = rx.wait().await;
    }
}
