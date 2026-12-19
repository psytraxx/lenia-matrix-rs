//! Frames to a video file, with the sound that was playing: ffmpeg encodes
//! the frames as they are drawn (at a steady `FPS`, in real time, so the
//! show hears the music as it plays) while a second ffmpeg records the
//! same output's monitor; both are muxed at the end.

use std::fs;
use std::io::Write;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

use crate::Sink;
use crate::leds::{Leds, layout};

pub const FPS: u64 = 60;
/// Video side, in pixels: 11 per LED.
const SIDE: usize = 704;

pub struct Video {
    out: String,
    encoder: Child,
    frames_in: ChildStdin,
    recorder: Child,
    layout: Vec<u16>,
    pixels: Vec<u32>,
    bytes: Vec<u8>,
    start: Instant,
    frame: u64,
    frames: u64,
    late: u64,
}

impl Video {
    /// Starts recording `secs` seconds to `out` (MP4), sound from the Pulse
    /// source `monitor`.
    pub fn start(secs: u64, out: &str, monitor: &str) -> Self {
        let mut encoder = Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-y",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "bgr0",
            ])
            .args([
                "-s",
                &format!("{SIDE}x{SIDE}"),
                "-r",
                &FPS.to_string(),
                "-i",
                "-",
            ])
            .args([
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p",
            ])
            .arg(format!("{out}.video.mp4"))
            .stdin(Stdio::piped())
            .spawn()
            .expect("cannot start ffmpeg");
        let frames_in = encoder.stdin.take().unwrap();
        let recorder = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "pulse", "-i", monitor])
            .args(["-t", &secs.to_string(), "-ac", "2", "-ar", "48000"])
            .arg(format!("{out}.audio.wav"))
            .spawn()
            .expect("cannot start ffmpeg");
        Self {
            out: out.to_string(),
            encoder,
            frames_in,
            recorder,
            layout: layout(SIDE, SIDE),
            pixels: vec![0; SIDE * SIDE],
            bytes: Vec::with_capacity(SIDE * SIDE * 4),
            start: Instant::now(),
            frame: 0,
            frames: secs * FPS,
            late: 0,
        }
    }

    /// Waits for both recordings and muxes them into the output.
    pub fn finish(self) {
        let Video {
            out,
            mut encoder,
            frames_in,
            mut recorder,
            late,
            ..
        } = self;
        drop(frames_in);
        encoder.wait().expect("ffmpeg failed");
        recorder.wait().expect("ffmpeg failed");
        let (video, audio) = (format!("{out}.video.mp4"), format!("{out}.audio.wav"));
        let ok = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-i", &video, "-i", &audio])
            .args([
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                "256k",
                "-shortest",
                &out,
            ])
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            let _ = (fs::remove_file(video), fs::remove_file(audio));
            println!("wrote {out} ({late} late frames)");
        } else {
            eprintln!("cannot mux {video} and {audio}");
        }
    }
}

impl Sink for Video {
    /// Frame `n` is due `n / FPS` seconds after the start.
    fn next(&mut self) -> Instant {
        let due = self.start + Duration::from_micros(self.frame * 1_000_000 / FPS);
        let now = Instant::now();
        if now < due {
            std::thread::sleep(due - now);
        } else if now - due > Duration::from_millis(1000 / FPS) {
            self.late += 1;
        }
        due
    }

    /// Keeps going until the length is reached.
    fn show(&mut self, leds: &Leds) -> bool {
        leds.paint(&self.layout, &mut self.pixels);
        self.bytes.clear();
        self.bytes
            .extend(self.pixels.iter().flat_map(|p| p.to_le_bytes()));
        self.frames_in
            .write_all(&self.bytes)
            .expect("ffmpeg stopped");
        self.frame += 1;
        self.frame < self.frames
    }
}
