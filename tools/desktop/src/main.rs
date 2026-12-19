//! Lenia on the desktop: the firmware's simulation, renderer and effects,
//! reacting to a soundcard input, in a window or recorded to a video.
//!
//!     cargo run --release                     # whatever the computer is playing
//!     cargo run --release -- <input>          # that input, by name
//!     cargo run --release -- choose           # pick the input from a list
//!     cargo run --release -- record [secs] [out.mp4]
//!                                             # record what is playing, with the
//!                                             # show, to a video (180 s, lenia.mp4)
//!
//! "Whatever is playing" is the monitor of the default output, through
//! PulseAudio or PipeWire's Pulse server. Esc quits the window. Recording
//! needs `ffmpeg`.

mod leds;
#[path = "../../../src/life/mod.rs"]
#[allow(dead_code)]
mod life;
mod screen;
mod soundcard;
mod video;

use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use leds::Leds;
use life::ports::{AudioIn, Canvas};
use life::render::{Renderer, Snapshot};
use life::show::Show;
use life::world::World;
use life::{STEP_HZ, species};
use screen::Screen;
use soundcard::Soundcard;
use video::Video;
use wled_audio_server::audio::choose_input_device;

/// At most this many steps are caught up per frame after a stall.
const MAX_CATCH_UP: u32 = 5;
/// How often the audio is logged.
const REPORT: Duration = Duration::from_secs(10);

/// Where finished frames go: a window or a video.
pub trait Sink {
    /// Waits until the next frame is due; returns when that is.
    fn next(&mut self) -> Instant;
    /// Shows a finished frame; returns whether to go on.
    fn show(&mut self, leds: &Leds) -> bool;
}

/// The Pulse source that hears the default output.
fn playback_monitor() -> Option<String> {
    let out = Command::new("pactl")
        .arg("get-default-sink")
        .output()
        .ok()?;
    let sink = String::from_utf8(out.stdout).ok()?;
    let sink = sink.trim();
    (out.status.success() && !sink.is_empty()).then(|| format!("{sink}.monitor"))
}

/// Captures from `monitor` through the Pulse device.
fn capture(monitor: &str) -> Option<String> {
    println!("audio: capturing {monitor}");
    // SAFETY: called before any other thread exists.
    unsafe { std::env::set_var("PULSE_SOURCE", monitor) };
    Some("pulse".into())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let clock = Instant::now();
    match args.first().map(String::as_str) {
        Some("record") => {
            let secs = args.get(1).map_or(180, |s| s.parse().expect("seconds"));
            let out = args.get(2).map_or("lenia.mp4", String::as_str);
            let monitor = playback_monitor().expect("no default output to record");
            let audio = Soundcard::start(capture(&monitor), clock);
            let mut video = Video::start(secs, out, &monitor);
            run(&audio, &mut video, clock);
            video.finish();
        }
        arg => {
            let device = match arg {
                Some("choose") => choose_input_device(),
                Some(name) => Some(name.to_string()),
                None => playback_monitor().map_or_else(choose_input_device, |m| capture(&m)),
            };
            let audio = Soundcard::start(device, clock);
            run(&audio, &mut Screen::new("Lenia", 768), clock);
        }
    }
}

/// Steps the world in real time and draws a frame whenever `sink` wants
/// one, until it has had enough.
fn run(audio: &impl AudioIn, sink: &mut impl Sink, clock: Instant) {
    let seed = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u32;
    let mut leds = Leds::new();
    let mut renderer = Renderer::EMPTY;
    let mut show = Show::new(&mut renderer, Leds::PROFILE, seed);
    println!("look: {:?}", show.look());

    let mut world = Box::new(World::EMPTY);
    world.start(seed);
    let mut prev = Box::new(Snapshot::EMPTY);
    let mut cur = Box::new(Snapshot::EMPTY);
    world.snapshot(&mut cur);
    let mut species = usize::MAX;

    let period = Duration::from_micros(1_000_000 / STEP_HZ as u64);
    let mut stepped_at = Instant::now();
    let mut reported = Instant::now();
    loop {
        let now = sink.next().max(stepped_at);
        let now_ms = (now - clock).as_millis() as u64;
        let mut n = 0;
        while now - stepped_at >= period {
            if n == MAX_CATCH_UP {
                stepped_at = now;
                break;
            }
            world.step(audio.audio(now_ms).as_ref());
            std::mem::swap(&mut prev, &mut cur);
            world.snapshot(&mut cur);
            stepped_at += period;
            n += 1;
        }
        if world.species() != species {
            species = world.species();
            let code = species::SPECIES[species].code;
            println!("species: {} ({})", code, life::world::creature(code).name);
        }

        let t = ((now - stepped_at).as_micros() * 256 / period.as_micros()).min(256) as u32;
        if let Some(look) = show.frame(&prev, &cur, t, now_ms, audio, &mut leds) {
            println!("look: {look:?}");
        }
        if !sink.show(&leds) {
            break;
        }

        if reported.elapsed() >= REPORT {
            reported = Instant::now();
            match audio.audio(now_ms) {
                Some(a) => println!(
                    "audio: level {}, bass {}, {} beats",
                    a.level, a.bass, a.beats
                ),
                None => println!("audio: none"),
            }
        }
    }
}
