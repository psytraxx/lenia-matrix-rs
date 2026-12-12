//! Lenia on the desktop: the firmware's simulation, renderer and effects in
//! a window, reacting to a soundcard input.
//!
//!     cargo run --release              # whatever the computer is playing
//!     cargo run --release -- <input>   # that input, by name
//!     cargo run --release -- choose    # pick the input from a list
//!
//! "Whatever is playing" is the monitor of the default output, through
//! PulseAudio or PipeWire's Pulse server. Esc quits.

#[path = "../../../src/life/mod.rs"]
#[allow(dead_code)]
mod life;
mod screen;
mod soundcard;

use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use life::ports::{AudioIn, Canvas};
use life::render::Snapshot;
use life::show::Show;
use life::world::World;
use life::{STEP_HZ, species};
use screen::Screen;
use soundcard::Soundcard;
use wled_audio_server::audio::choose_input_device;

/// At most this many steps are caught up per frame after a stall.
const MAX_CATCH_UP: u32 = 5;
/// How often the audio is logged.
const REPORT: Duration = Duration::from_secs(10);

/// The input to capture: as named, chosen from a list, or by default the
/// monitor of the default output (falling back to the list without one).
fn input() -> Option<String> {
    match std::env::args().nth(1).as_deref() {
        Some("choose") => choose_input_device(),
        Some(name) => Some(name.to_string()),
        None => match playback_monitor() {
            Some(monitor) => {
                println!("audio: capturing {monitor}");
                // SAFETY: no other threads exist yet.
                unsafe { std::env::set_var("PULSE_SOURCE", monitor) };
                Some("pulse".into())
            }
            None => choose_input_device(),
        },
    }
}

/// The Pulse source that hears the default output.
fn playback_monitor() -> Option<String> {
    let out = Command::new("pactl").arg("get-default-sink").output().ok()?;
    let sink = String::from_utf8(out.stdout).ok()?;
    let sink = sink.trim();
    (out.status.success() && !sink.is_empty()).then(|| format!("{sink}.monitor"))
}

fn main() {
    let device = input();
    let clock = Instant::now();
    let seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos() as u32;

    let audio = Soundcard::start(device, clock);
    let mut screen = Screen::new("Lenia", 768);
    let mut show = Show::new(Screen::PROFILE, seed);
    println!("effects: {:?}", show.effects());

    let mut world = Box::new(World::EMPTY);
    world.start(seed);
    let mut prev = Box::new(Snapshot::EMPTY);
    let mut cur = Box::new(Snapshot::EMPTY);
    world.snapshot(&mut cur);
    let mut species = usize::MAX;

    let period = Duration::from_micros(1_000_000 / STEP_HZ as u64);
    let mut stepped_at = Instant::now();
    let mut reported = Instant::now();
    while screen.is_open() {
        let now = Instant::now();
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
        if let Some(effects) = show.frame(&prev, &cur, t, now_ms, &audio, &mut screen) {
            println!("effects: {effects:?}");
        }
        screen.present();

        if reported.elapsed() >= REPORT {
            reported = Instant::now();
            match audio.audio(now_ms) {
                Some(a) => println!("audio: level {}, bass {}, {} beats", a.level, a.bass, a.beats),
                None => println!("audio: none"),
            }
        }
    }
}
