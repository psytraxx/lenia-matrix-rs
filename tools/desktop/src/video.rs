//! Frames to a 4K video file, with the sound that was playing: each frame
//! is drawn off screen and read back, and ffmpeg hands it to the card's
//! hardware encoder (VAAPI: colour conversion and HEVC on the GPU) at a
//! steady `FPS`, in real time, so the show hears the music as it plays. A
//! second ffmpeg records the same output's monitor; both are muxed at the
//! end.

use std::fs;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::gpu::Gpu;

pub const FPS: u64 = 60;

pub struct Video {
    gpu: Gpu,
    out: String,
    encoder: Child,
    /// Frames to the writer thread, which feeds the encoder and hands the
    /// buffers back.
    frames_in: SyncSender<Vec<u8>>,
    spare: Receiver<Vec<u8>>,
    writer: JoinHandle<()>,
    recorder: Child,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
    start: Instant,
    frame: u64,
    frames: u64,
    late: u64,
}

impl Video {
    pub const SIZE: (u32, u32) = (3840, 2160);
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

    /// Starts recording `secs` seconds to `out` (MP4), sound from the Pulse
    /// source `monitor`.
    pub fn start(gpu: &Gpu, secs: u64, out: &str, monitor: &str) -> Self {
        let (w, h) = Self::SIZE;
        let node = gpu.render_node().expect("no render node for the GPU's video encoder");
        let mut encoder = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-vaapi_device", &node])
            .args(["-f", "rawvideo", "-pix_fmt", "bgr0", "-s", &format!("{w}x{h}")])
            .args(["-r", &FPS.to_string(), "-i", "-"])
            .args(["-vf", "hwupload,scale_vaapi=format=nv12", "-c:v", "hevc_vaapi", "-qp", "20"])
            .arg(format!("{out}.video.mp4"))
            .stdin(Stdio::piped())
            .spawn()
            .expect("cannot start ffmpeg");
        let mut pipe = encoder.stdin.take().unwrap();
        let (frames_in, frames) = sync_channel::<Vec<u8>>(1);
        let (give_back, spare) = sync_channel(3);
        for _ in 0..3 {
            give_back.send(vec![0u8; (w * h * 4) as usize]).unwrap();
        }
        let writer = std::thread::spawn(move || {
            for frame in frames {
                pipe.write_all(&frame).expect("ffmpeg stopped");
                let _ = give_back.send(frame);
            }
        });
        let recorder = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "pulse", "-i", monitor])
            .args(["-t", &secs.to_string(), "-ac", "2", "-ar", "48000"])
            .arg(format!("{out}.audio.wav"))
            .spawn()
            .expect("cannot start ffmpeg");
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("video"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Self::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let readback = gpu.buffer("video", (w * h * 4) as u64, wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        println!("recording {secs} s at {w}x{h}, {FPS} fps, to {out}");
        Self {
            gpu: gpu.clone(),
            out: out.to_string(),
            encoder,
            frames_in,
            spare,
            writer,
            recorder,
            texture,
            view,
            readback,
            start: Instant::now(),
            frame: 0,
            frames: secs * FPS,
            late: 0,
        }
    }

    /// Waits until the next frame is due and returns when that is; `None`
    /// once the length is reached.
    pub fn next(&mut self) -> Option<Instant> {
        if self.frame >= self.frames {
            return None;
        }
        let due = self.start + Duration::from_micros(self.frame * 1_000_000 / FPS);
        let now = Instant::now();
        if now < due {
            std::thread::sleep(due - now);
        } else if now - due > Duration::from_millis(1000 / FPS) {
            self.late += 1;
        }
        Some(due)
    }

    /// Where the frame is drawn.
    pub fn target(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Reads the drawn frame back and hands it to the encoder.
    pub fn push(&mut self) {
        let (w, h) = Self::SIZE;
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.gpu.queue.submit([enc.finish()]);
        let mut frame = self.spare.recv().expect("writer stopped");
        self.gpu.read_into(&self.readback, &mut frame);
        self.frames_in.send(frame).expect("writer stopped");
        self.frame += 1;
    }

    /// Waits for both recordings and muxes them into the output.
    pub fn finish(self) {
        let Video { out, mut encoder, frames_in, writer, mut recorder, late, .. } = self;
        drop(frames_in);
        writer.join().expect("writer failed");
        encoder.wait().expect("ffmpeg failed");
        recorder.wait().expect("ffmpeg failed");
        let (video, audio) = (format!("{out}.video.mp4"), format!("{out}.audio.wav"));
        let ok = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-i", &video, "-i", &audio])
            .args(["-c:v", "copy", "-c:a", "aac", "-b:a", "256k", "-shortest", "-movflags", "+faststart", &out])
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
