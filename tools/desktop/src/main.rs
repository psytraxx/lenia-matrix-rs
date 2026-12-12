//! Lenia on the desktop, on the GPU: the firmware's curator, director and
//! effects, with the simulation and the drawing on the graphics card, at
//! 2048×2048 cells instead of 64×64, full screen (4K and beyond), reacting
//! to a soundcard input; or recorded to a video.
//!
//!     cargo run --release                     # whatever the computer is playing
//!     cargo run --release -- <input>          # that input, by name
//!     cargo run --release -- choose           # pick the input from a list
//!     cargo run --release -- record [secs] [out.mp4]
//!                                             # record what is playing, with the
//!                                             # show, to a 4K video (180 s, lenia.mp4)
//!
//! "Whatever is playing" is the monitor of the default output, through
//! PulseAudio or PipeWire's Pulse server. F or F11 toggles full screen, Esc
//! or Q quits. Recording needs `ffmpeg` with VAAPI.

#[path = "../../../src/life/mod.rs"]
#[allow(dead_code)]
mod life;
mod field;
mod gpu;
mod show;
mod soundcard;
mod video;
mod window;

use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use field::GpuField;
use gpu::Gpu;
use life::ports::AudioIn;
use life::world::World;
use life::{STEP_HZ, species};
use show::Show;
use soundcard::Soundcard;
use video::Video;
use wled_audio_server::audio::choose_input_device;

/// At most this many steps are caught up per frame after a stall.
const MAX_CATCH_UP: u32 = 5;
/// How often the audio and the timing are logged.
const REPORT: Duration = Duration::from_secs(10);

/// The Pulse source that hears the default output.
fn playback_monitor() -> Option<String> {
    let out = Command::new("pactl").arg("get-default-sink").output().ok()?;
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
    let instance = wgpu::Instance::default();
    match args.first().map(String::as_str) {
        Some("record") => {
            let secs = args.get(1).map_or(180, |s| s.parse().expect("seconds"));
            let out = args.get(2).map_or("lenia.mp4", String::as_str);
            let monitor = playback_monitor().expect("no default output to record");
            let audio = Soundcard::start(capture(&monitor), clock);
            let gpu = Gpu::new(&instance, None);
            let mut stage = Stage::new(&gpu, Video::FORMAT, audio, clock);
            let mut video = Video::start(&gpu, secs, out, &monitor);
            while let Some(now) = video.next() {
                stage.frame(now, video.target(), Video::SIZE);
                video.push();
            }
            video.finish();
        }
        arg => {
            let device = match arg {
                Some("choose") => choose_input_device(),
                Some(name) => Some(name.to_string()),
                None => playback_monitor().map_or_else(choose_input_device, |m| capture(&m)),
            };
            let audio = Soundcard::start(device, clock);
            window::run(instance, audio, clock);
        }
    }
}

/// The show in real time: steps the world as the clock says and draws a
/// frame whenever asked.
pub struct Stage<A: AudioIn> {
    world: World<GpuField>,
    show: Show,
    audio: A,
    clock: Instant,
    stepped_at: Instant,
    species: usize,
    reported: Instant,
    /// Steps and frames since the last report, and their time.
    steps: u32,
    step_time: Duration,
    frames: u32,
}

impl<A: AudioIn> Stage<A> {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, audio: A, clock: Instant) -> Self {
        let seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos() as u32;
        let show = Show::new(gpu, format, seed);
        println!("look: {:?}", show.look());
        let mut world = World::new(GpuField::new(gpu));
        world.start(seed);
        Self {
            world,
            show,
            audio,
            clock,
            stepped_at: Instant::now(),
            species: usize::MAX,
            reported: Instant::now(),
            steps: 0,
            step_time: Duration::ZERO,
            frames: 0,
        }
    }

    /// Catches the world up to `now` and draws it onto `target`.
    pub fn frame(&mut self, now: Instant, target: &wgpu::TextureView, size: (u32, u32)) {
        let period = Duration::from_micros(1_000_000 / STEP_HZ as u64);
        let now = now.max(self.stepped_at);
        let now_ms = (now - self.clock).as_millis() as u64;
        let mut n = 0;
        while now - self.stepped_at >= period {
            if n == MAX_CATCH_UP {
                self.stepped_at = now;
                break;
            }
            let t = Instant::now();
            self.world.step(self.audio.audio(now_ms).as_ref());
            self.step_time += t.elapsed();
            self.steps += 1;
            self.stepped_at += period;
            n += 1;
        }
        if self.world.species() != self.species {
            self.species = self.world.species();
            let code = species::SPECIES[self.species].code;
            println!("species: {} ({})", code, life::world::creature(code).name);
        }

        let t = ((now - self.stepped_at).as_micros() * 256 / period.as_micros()).min(256) as u32;
        let hue = self.world.hue();
        if let Some(look) = self.show.frame(&self.world.field, hue, t, now_ms, &self.audio, target, size) {
            println!("look: {look:?}");
        }
        self.frames += 1;

        if self.reported.elapsed() >= REPORT {
            let secs = self.reported.elapsed().as_secs_f32();
            let step_ms = self.step_time.as_secs_f32() * 1000.0 / self.steps.max(1) as f32;
            println!("frames: {:.0} fps at {}x{}, step {step_ms:.2} ms", self.frames as f32 / secs, size.0, size.1);
            match self.audio.audio(now_ms) {
                Some(a) => println!("audio: level {}, bass {}, {} beats", a.level, a.bass, a.beats),
                None => println!("audio: none"),
            }
            self.reported = Instant::now();
            (self.steps, self.step_time, self.frames) = (0, Duration::ZERO, 0);
        }
    }
}
