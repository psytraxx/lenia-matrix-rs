//! Live audio, as sent by a WLED AudioSync v2 sender such as
//! `wled-audio-server-rs`: about 47 UDP packets a second, to the multicast
//! group 239.0.0.1 and broadcast, port 11988.
//!
//! Packet (44 bytes, little-endian): header `"00002\0"`, 2 unused bytes,
//! `sampleRaw: f32`, `sampleSmth: f32` (0..255, auto-levelled), `samplePeak:
//! u8` (1 on a beat), `frameCounter: u8`, `fftResult: [u8; 16]` (60-6000 Hz,
//! log-spaced), `zeroCrossingCount: u16`, `FFT_Magnitude: f32`,
//! `FFT_MajorPeak: f32`.

pub const PORT: u16 = 11988;
pub const GROUP: [u8; 4] = [239, 0, 0, 1];
/// Without a packet for this long the audio counts as gone.
pub const TIMEOUT_MS: u64 = 2000;

const HEADER: &[u8; 6] = b"00002\0";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Audio {
    /// Smoothed loudness, 0..=255.
    pub level: u8,
    /// Mean of the lowest 4 bands (60-~200 Hz), 0..=255.
    pub bass: u8,
    /// Beats so far (rising edges of `samplePeak`).
    pub beats: u32,
    /// Whether the last packet flagged a beat.
    peak: bool,
    /// When the last packet arrived (caller's clock), 0 = never.
    pub at_ms: u64,
}

impl Audio {
    pub const SILENT: Audio = Audio {
        level: 0,
        bass: 0,
        beats: 0,
        peak: false,
        at_ms: 0,
    };

    /// Takes in one packet received at `now_ms`; ignores anything that is
    /// not an AudioSync v2 packet. Returns whether it was one.
    pub fn update(&mut self, packet: &[u8], now_ms: u64) -> bool {
        if packet.len() < 44 || &packet[..6] != HEADER {
            return false;
        }
        let smth = f32::from_le_bytes([packet[12], packet[13], packet[14], packet[15]]);
        self.level = if smth.is_finite() {
            smth.clamp(0.0, 255.0) as u8
        } else {
            0
        };
        let bins = &packet[18..34];
        self.bass = (bins[..4].iter().map(|&b| b as u32).sum::<u32>() / 4) as u8;
        let peak = packet[16] != 0;
        if peak && !self.peak {
            self.beats = self.beats.wrapping_add(1);
        }
        self.peak = peak;
        self.at_ms = now_ms.max(1);
        true
    }

    /// This audio if it is current at `now_ms`, `None` if it has gone quiet
    /// (no sender, or the sender stopped).
    pub fn live(&self, now_ms: u64) -> Option<&Audio> {
        (self.at_ms != 0 && now_ms.saturating_sub(self.at_ms) < TIMEOUT_MS).then_some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(smth: f32, peak: u8, bass: u8) -> [u8; 44] {
        let mut p = [0u8; 44];
        p[..6].copy_from_slice(HEADER);
        p[12..16].copy_from_slice(&smth.to_le_bytes());
        p[16] = peak;
        p[18..22].copy_from_slice(&[bass; 4]);
        p
    }

    #[test]
    fn parses_and_counts_beats() {
        let mut a = Audio::SILENT;
        assert!(a.live(0).is_none());
        assert!(!a.update(b"not audio", 10));
        assert!(a.update(&packet(128.5, 0, 200), 10));
        assert_eq!((a.level, a.bass, a.beats), (128, 200, 0));
        assert!(a.update(&packet(300.0, 1, 0), 20));
        assert!(a.update(&packet(10.0, 1, 0), 40));
        assert!(a.update(&packet(10.0, 0, 0), 60));
        assert!(a.update(&packet(10.0, 1, 0), 80));
        assert_eq!((a.level, a.beats), (10, 2));
        assert!(a.live(80 + TIMEOUT_MS - 1).is_some());
        assert!(a.live(80 + TIMEOUT_MS).is_none());
    }
}
