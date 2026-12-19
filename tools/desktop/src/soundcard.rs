//! Audio adapter: captures a soundcard input and analyses it exactly as
//! `wled-audio-server` does before sending, then reads each result through
//! the same AudioSync packet parser as the device, so the show reacts the
//! same on both.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use wled_audio_server::audio::open_capture_stream;
use wled_audio_server::dsp::DspProcessor;
use wled_audio_server::packet::AudioSyncPacketV2;

use crate::life::audio::Audio;
use crate::life::ports::AudioIn;

pub struct Soundcard {
    latest: Arc<Mutex<Audio>>,
}

impl Soundcard {
    /// Starts capturing from the input named `device` (the default input
    /// when `None`) on a thread of its own, timed by `clock`. If capture
    /// fails the show runs silent.
    pub fn start(device: Option<String>, clock: Instant) -> Self {
        let latest = Arc::new(Mutex::new(Audio::SILENT));
        let shared = latest.clone();
        std::thread::spawn(move || {
            // The stream must stay on the thread that opened it.
            let (_stream, rate, rx, _drops) = match open_capture_stream(device.as_deref()) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("audio: {e:#}, running without");
                    return;
                }
            };
            let mut dsp = DspProcessor::new(rate);
            let mut counter = 0u8;
            for samples in rx {
                for f in dsp.push_samples(&samples) {
                    let packet = AudioSyncPacketV2 {
                        sample_raw: f.sample_raw,
                        sample_smth: f.sample_smth,
                        sample_peak: f.sample_peak,
                        fft_result: f.fft_result,
                        zero_crossing_count: f.zero_crossing_count,
                        fft_magnitude: f.fft_magnitude,
                        fft_major_peak: f.fft_major_peak,
                    };
                    counter = counter.wrapping_add(1);
                    let now = clock.elapsed().as_millis() as u64;
                    shared
                        .lock()
                        .unwrap()
                        .update(&packet.to_bytes(counter), now);
                }
            }
        });
        Self { latest }
    }
}

impl AudioIn for Soundcard {
    fn audio(&self, now_ms: u64) -> Option<Audio> {
        self.latest.lock().unwrap().live(now_ms).copied()
    }
}
