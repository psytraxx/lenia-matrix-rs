use embassy_executor::task;
use embassy_time::Instant;
use esp_hal::system::Cpu;
use crate::console::println;
use static_cell::ConstStaticCell;

use crate::control;
use crate::life::ports::Canvas;
use crate::life::render::Snapshot;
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
    println!("Starting display_task() on core {}", Cpu::current() as usize);

    static PREV: ConstStaticCell<Snapshot> = ConstStaticCell::new(Snapshot::EMPTY);
    static CUR: ConstStaticCell<Snapshot> = ConstStaticCell::new(Snapshot::EMPTY);
    let mut prev = PREV.take();
    let mut cur = CUR.take();
    let mut show = Show::new(FBType::PROFILE, esp_hal::rng::Rng::new().random());
    println!("look: {:?}", show.look());
    control::publish(show.look());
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
        // Each of the two buffers takes a new brightness when it comes
        // round: the OE window stays in place while drawing.
        if fb.brightness() != control::brightness() {
            fb.set_brightness(control::brightness());
        }
        show.control(control::controls());
        let t0 = Instant::now();
        if let Some(look) = show.frame(prev, cur, t, t0.as_millis(), &NetAudio, fb) {
            println!("look: {:?}", look);
            control::publish(look);
        }
        RENDER_US.store(t0.elapsed().as_micros() as u32, Ordering::Relaxed);
        tx.signal(fb);
        fb = rx.wait().await;
    }
}
