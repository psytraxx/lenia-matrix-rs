//! Desktop preview of the Lenia matrix: runs the exact firmware simulation
//! and renderer, and writes what the panel would show to `out/`.
//!
//!     cargo run --release                  # out/lenia.gif + stills
//!     cargo run --release -- gif <species> # out/<species>.gif, 60 s
//!     cargo run --release -- species       # how and when each species' scenes end
//!     cargo run --release -- gallery       # one still per species ($AT s)
//!     cargo run --release -- frames        # 0.5 s frames across a change
//!     cargo run --release -- bench         # step time on this machine
//!     cargo run --release -- combos        # ../../docs/media/<combo>.gif, 5 s each, 128 BPM
//!     cargo run --release -- palettes      # ../../docs/media/palette-<name>.gif, likewise
//!     cargo run --release -- symbols       # ../../docs/media/symbol-<name>.gif, likewise
//!     cargo run --release -- page          # ../../src/net/pages/looks.js, the web page's looks and pictures
//!
//! Frames show the panel's 6-bit dithered levels at full brightness (the
//! device dims via the OE window), drawn as round LED dots.

#[path = "../../../src/life/mod.rs"]
#[allow(dead_code)]
mod life;

use std::cell::Cell;
use std::fs::{self, File};
use std::io::BufWriter;
use std::time::Instant;

use embedded_graphics::pixelcolor::{Rgb888, RgbColor};
use life::audio::Audio;
use life::effects::{COMBOS, Effect, Mix};
use life::palette::{PALETTES, Palette, Tint};
use life::ports::{AudioIn, Canvas, Profile};
use life::render::{Cues, Renderer, Snapshot};
use life::show::Show;
use life::species::SPECIES;
use life::symbols::SYMBOLS;
use life::world::{End, World};
use life::{N, STEP_HZ};

const LED: usize = 5; // screen pixels per LED
const IMG: usize = N * LED;

/// Audio adapter: none, the preview runs silent.
struct Silence;

impl AudioIn for Silence {
    fn audio(&self, _now_ms: u64) -> Option<Audio> {
        None
    }
}

/// An AudioSync v2 packet with the fields the show reads.
fn packet(level: f32, peak: bool, bass: u8) -> [u8; 44] {
    let mut p = [0u8; 44];
    p[..6].copy_from_slice(b"00002\0");
    p[12..16].copy_from_slice(&level.to_le_bytes());
    p[16] = peak as u8;
    p[18..22].copy_from_slice(&[bass; 4]);
    p
}

/// Audio adapter: a steady four-on-the-floor at `BPM`, loud, each kick a
/// burst of bass that decays until the next.
struct Beat(Cell<Audio>);

const BPM: u64 = 128;

impl AudioIn for Beat {
    fn audio(&self, now_ms: u64) -> Option<Audio> {
        let beat_ms = 60_000 / BPM;
        let phase = (now_ms % beat_ms) as f32 / beat_ms as f32;
        let mut a = self.0.get();
        let bass = (255.0 * (1.0 - phase) * (1.0 - phase)) as u8;
        a.update(&packet(200.0 - 60.0 * phase, phase < 0.1, bass), now_ms);
        self.0.set(a);
        a.live(now_ms).copied()
    }
}

/// Display adapter: an image of the panel, as it looks with the panel's
/// profile.
struct Img(Vec<u8>);

impl Canvas for Img {
    const PROFILE: Profile = Profile {
        gamma: 2.0,
        planes: 6,
    };

    fn set(&mut self, x: i32, y: i32, c: Rgb888) {
        let cr = (LED as f32 - 1.0) / 2.0;
        for ly in 0..LED {
            for lx in 0..LED {
                let d2 = (lx as f32 - cr).powi(2) + (ly as f32 - cr).powi(2);
                if d2 > (cr + 0.3).powi(2) {
                    continue;
                }
                let i = ((y as usize * LED + ly) * IMG + x as usize * LED + lx) * 3;
                self.0[i..i + 3].copy_from_slice(&[c.r(), c.g(), c.b()]);
            }
        }
    }
}

fn write_png(path: &str, rgb: &[u8]) {
    let w = BufWriter::new(File::create(path).expect("create png"));
    let mut enc = png::Encoder::new(w, IMG as u32, IMG as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(rgb).unwrap();
}

/// Runs the world in real time terms: `secs` of simulation rendered at `fps`,
/// blending between steps like the device, silent, effects as the director
/// picks them. Calls `frame` for each image.
fn run(world: &mut World, secs: u32, fps: u32, frame: impl FnMut(u32, &[u8])) {
    let mut renderer = Renderer::EMPTY;
    let mut show = Show::new(&mut renderer, Img::PROFILE, 1);
    run_with(
        world,
        secs,
        fps,
        &Silence,
        |prev, cur, t, now, img| {
            show.frame(prev, cur, t, now, &Silence, img);
        },
        frame,
    );
}

/// [`run`], with `audio` and drawing each frame with `draw`.
fn run_with(
    world: &mut World,
    secs: u32,
    fps: u32,
    audio: &impl AudioIn,
    mut draw: impl FnMut(&Snapshot, &Snapshot, u32, u64, &mut Img),
    mut frame: impl FnMut(u32, &[u8]),
) {
    let mut prev = Box::new(Snapshot::EMPTY);
    let mut cur = Box::new(Snapshot::EMPTY);
    world.snapshot(&mut cur);
    let mut steps = 0u64;
    let mut img = Img(vec![0; IMG * IMG * 3]);
    for f in 0..secs * fps {
        // Simulation time at this frame, in steps (fractional part blends).
        let t_steps = f as u64 * STEP_HZ as u64 * 256 / fps as u64;
        let now = f as u64 * 1000 / fps as u64;
        while (steps + 1) * 256 <= t_steps {
            world.step(audio.audio(now).as_ref());
            steps += 1;
            std::mem::swap(&mut prev, &mut cur);
            world.snapshot(&mut cur);
        }
        let t = (t_steps - steps * 256) as u32;
        draw(&prev, &cur, t, now, &mut img);
        frame(f, &img.0);
    }
}

fn gif(path: &str, world: &mut World, secs: u32, fps: u32) {
    let mut gif = gif::Encoder::new(
        BufWriter::new(File::create(path).unwrap()),
        IMG as u16,
        IMG as u16,
        &[],
    )
    .unwrap();
    gif.set_repeat(gif::Repeat::Infinite).unwrap();
    run(world, secs, fps, |_, rgb| {
        let mut frame = gif::Frame::from_rgb_speed(IMG as u16, IMG as u16, rgb, 20);
        frame.delay = (100 / fps) as u16;
        gif.write_frame(&frame).unwrap();
    });
    println!("wrote {path}");
}

fn new_world(seed: u32, pinned: Option<usize>) -> Box<World> {
    let mut w = Box::new(World::EMPTY);
    w.pinned = pinned;
    w.start(seed);
    w
}

/// Runs one scene of a species from a clean world, `n` times with different
/// seeds; returns how each ended and when.
fn rate(species: usize, n: u32) -> Vec<(End, u32)> {
    (0..n)
        .map(|seed| {
            let mut w = new_world(seed * 7919 + 1, Some(species));
            loop {
                w.step(None);
                if let Some(e) = w.last_end {
                    break e;
                }
            }
        })
        .collect()
}

fn species() {
    let ratings: Vec<_> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..SPECIES.len())
            .map(|i| s.spawn(move || rate(i, 6)))
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for (sp, ends) in SPECIES.iter().zip(ratings) {
        let scenes: String = ends
            .iter()
            .map(|(e, age)| format!(" {e:?}@{:.1}s", *age as f32 / STEP_HZ as f32))
            .collect();
        println!("{:>7}{scenes}", sp.code);
    }
}

fn bench() {
    let mut w = new_world(1, None);
    let n = 500;
    let t = Instant::now();
    for _ in 0..n {
        w.step(None);
    }
    println!("{:.1} µs/step", t.elapsed().as_secs_f64() * 1e6 / n as f64);
}

/// README clips: `CLIP_S` seconds (after `WARMUP_S`) to the 128 BPM beat,
/// coloured for a monitor (as the desktop app shows it), where the README
/// is seen.
const CLIP_S: u32 = 5;
const WARMUP_S: u32 = 2;
const CLIP_FPS: u32 = 25;
const MEDIA: &str = "../../docs/media";

/// Writes one clip of a fresh world (`seed`) with `mix` held fixed.
fn clip(path: &str, seed: u32, mix: Mix) {
    let mut gif = gif::Encoder::new(
        BufWriter::new(File::create(path).unwrap()),
        IMG as u16,
        IMG as u16,
        &[],
    )
    .unwrap();
    gif.set_repeat(gif::Repeat::Infinite).unwrap();
    run_mix(seed, mix, |f, rgb| {
        if f >= WARMUP_S * CLIP_FPS {
            let mut frame = gif::Frame::from_rgb_speed(IMG as u16, IMG as u16, rgb, 10);
            frame.delay = (100 / CLIP_FPS) as u16;
            gif.write_frame(&frame).unwrap();
        }
    });
    println!("wrote {path}");
}

/// Draws a fresh world (`seed`) with `mix` held fixed, to the beat, for
/// the length of a clip and its warm-up.
fn run_mix(seed: u32, mix: Mix, frame: impl FnMut(u32, &[u8])) {
    let audio = Beat(Cell::new(Audio::SILENT));
    let mut r = Renderer::EMPTY;
    r.start(Profile {
        gamma: 1.0,
        planes: 8,
    });
    let mut w = new_world(seed, None);
    run_with(
        &mut w,
        WARMUP_S + CLIP_S,
        CLIP_FPS,
        &audio,
        |prev, cur, t, now, img| {
            let cues = Cues {
                now_ms: now,
                audio: audio.audio(now),
                mix,
            };
            r.render(prev, cur, t, &cues, img);
        },
        frame,
    );
}

/// The looks the web page offers: name, effects, palette, and the world
/// in the picture.
const LOOKS: &[(&str, &[Effect], Palette, u32)] = &[
    ("Star circuit", &[Effect::Kaleido], Palette::Circuit, 346),
    (
        "Hyperspace",
        &[Effect::Tunnel, Effect::Trails],
        Palette::Natural,
        470,
    ),
    ("Neon maze", &[Effect::Neon], Palette::Circuit, 408),
    ("UV room", &[Effect::Warp], Palette::Blacklight, 36),
    (
        "Vortices",
        &[Effect::Swirl, Effect::Trails],
        Palette::Natural,
        160,
    ),
    ("LED wall", &[Effect::Chase], Palette::Natural, 377),
];
/// The frame of a clip the picture is.
const PICTURE_AT: u32 = 94;

/// Writes the page's looks and the pictures of them and of the symbols.
fn page() {
    let mut js = String::from(
        "// GENERATED by `cargo run --release -- page` in tools/preview.\nconst LOOKS = [\n",
    );
    for (i, &(name, effects, palette, seed)) in LOOKS.iter().enumerate() {
        let mut rgb = Vec::new();
        run_mix(
            seed,
            Mix {
                tint: Tint {
                    from: palette,
                    to: palette,
                    t: 256,
                },
                ..Mix::of(effects)
            },
            |f, img| {
                if f == PICTURE_AT {
                    // The middle of each LED.
                    let led =
                        |i: usize| ((i / N * LED + LED / 2) * IMG + i % N * LED + LED / 2) * 3;
                    rgb = (0..N * N)
                        .flat_map(|i| img[led(i)..led(i) + 3].to_vec())
                        .collect();
                }
            },
        );
        let fx = effects
            .iter()
            .map(|e| format!("{e:?}"))
            .collect::<Vec<_>>()
            .join("\",\"");
        let (comma, img) = (if i > 0 { ",\n" } else { "" }, data_url(&rgb));
        js += &format!(
            r#"{comma}{{"name":"{name}","fx":["{fx}"],"palette":"{palette:?}","img":"{img}"}}"#
        );
    }
    js += "\n];\nconst SYMBOLS = {\n";
    for (i, (name, mask)) in SYMBOLS.iter().enumerate() {
        let levels = mask
            .iter()
            .flat_map(|row| row.chars().map(|c| c.to_digit(16).unwrap_or(0) as u8 * 17));
        let rgb: Vec<u8> = levels.flat_map(|l| [l; 3]).collect();
        js += &format!(
            r#"{}"{name}":"{}""#,
            if i > 0 { ",\n" } else { "" },
            data_url(&rgb)
        );
    }
    js += "\n};\n";
    fs::write("../../src/net/pages/looks.js", &js).unwrap();
    println!("wrote looks.js, {} bytes", js.len());
}

/// A panel's worth of `rgb` as a GIF in a `data:` URL.
fn data_url(rgb: &[u8]) -> String {
    const BASE64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::new();
    let frame = gif::Frame::from_rgb_speed(N as u16, N as u16, rgb, 1);
    gif::Encoder::new(&mut bytes, N as u16, N as u16, &[])
        .unwrap()
        .write_frame(&frame)
        .unwrap();
    let mut url = String::from("data:image/gif;base64,");
    for three in bytes.chunks(3) {
        let bits = (0..3).fold(0, |b, i| b << 8 | *three.get(i).unwrap_or(&0) as usize);
        url.extend((0..4).map(|k| {
            if k <= three.len() {
                BASE64[bits >> (18 - 6 * k) & 63] as char
            } else {
                '='
            }
        }));
    }
    url
}

/// One clip per effect combination, at full strength, natural colours; and
/// one of sparkle on its own.
fn combos() {
    fs::create_dir_all(MEDIA).unwrap();
    std::thread::scope(|s| {
        for (i, combo) in COMBOS.iter().enumerate() {
            s.spawn(move || {
                clip(
                    &format!("{MEDIA}/{}.gif", combo_name(combo)),
                    i as u32 * 31 + 5,
                    Mix::of(combo),
                );
            });
        }
        s.spawn(|| {
            clip(
                &format!("{MEDIA}/sparkle.gif"),
                77,
                Mix {
                    sparkle: 1.0,
                    ..Mix::default()
                },
            )
        });
    });
}

/// One clip per symbol, at full strength over the plain picture.
fn symbols() {
    fs::create_dir_all(MEDIA).unwrap();
    std::thread::scope(|s| {
        for (i, (name, _)) in SYMBOLS.iter().enumerate() {
            s.spawn(move || {
                let mix = Mix {
                    symbol: 1.0,
                    glyph: i,
                    ..Mix::default()
                };
                let name = name.to_lowercase();
                clip(
                    &format!("{MEDIA}/symbol-{name}.gif"),
                    i as u32 * 13 + 3,
                    mix,
                );
            });
        }
    });
}

/// One clip per palette: the same scene with the warp, so only the colours
/// differ.
fn palettes() {
    fs::create_dir_all(MEDIA).unwrap();
    std::thread::scope(|s| {
        for &palette in PALETTES {
            s.spawn(move || {
                let tint = Tint {
                    from: palette,
                    to: palette,
                    t: 256,
                };
                let mix = Mix {
                    warp: 1.0,
                    tint,
                    ..Mix::default()
                };
                let name = format!("{palette:?}").to_lowercase();
                clip(&format!("{MEDIA}/palette-{name}.gif"), 36, mix);
            });
        }
    });
}

/// File name for a combination: its effects, lower case, joined by `-`
/// (`none` without).
fn combo_name(combo: &[Effect]) -> String {
    if combo.is_empty() {
        return "none".into();
    }
    combo
        .iter()
        .map(|e| format!("{e:?}").to_lowercase())
        .collect::<Vec<_>>()
        .join("-")
}

fn main() {
    fs::create_dir_all("out").unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("species") => species(),
        Some("bench") => bench(),
        Some("combos") => combos(),
        Some("palettes") => palettes(),
        Some("symbols") => symbols(),
        Some("page") => page(),
        Some("frames") => {
            // Frames every 0.5 s across the first scene changes.
            fs::create_dir_all("out/frames").unwrap();
            let mut w = new_world(9, None);
            run(&mut w, 18, 2, |f, rgb| {
                if f >= 18 {
                    write_png(&format!("out/frames/{:03}.png", f * 5), rgb);
                }
            });
        }
        Some("gallery") => {
            // Each species, $AT s into its first scene (default 2).
            fs::create_dir_all("out/gallery").unwrap();
            let at = std::env::var("AT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(2u32);
            std::thread::scope(|s| {
                for (i, sp) in SPECIES.iter().enumerate() {
                    s.spawn(move || {
                        let mut w = new_world(3, Some(i));
                        run(&mut w, at, 1, |f, rgb| {
                            if f == at - 1 {
                                write_png(&format!("out/gallery/{i:02}_{}.png", sp.code), rgb);
                            }
                        });
                    });
                }
            });
        }
        Some("gif") => {
            let name = args.get(1).expect("species name");
            let i = SPECIES
                .iter()
                .position(|s| s.code == name)
                .expect("no such species");
            let mut w = new_world(1, Some(i));
            gif(&format!("out/{name}.gif"), &mut w, 60, 15);
        }
        _ => {
            let mut w = new_world(0x1EA1A, None);
            gif("out/lenia.gif", &mut w, 40, 15);
            let mut w = new_world(0x1EA1A, None);
            run(&mut w, 240, 1, |f, rgb| {
                if f % 20 == 0 {
                    write_png(&format!("out/still_{:03}s.png", f), rgb);
                }
            });
            println!("wrote stills");
        }
    }
}

/// 15 minutes of the curator, optionally with loud synthetic audio (two
/// beats a second): returns (scenes, cut short).
#[cfg(test)]
fn scenes(audio: bool) -> (u32, u32) {
    let mut w = new_world(9, None);
    let mut au = Audio::SILENT;
    let (mut scenes, mut early) = (0, 0);
    for k in 0..(STEP_HZ * 60 * 15) {
        au.update(&packet(230.0, k % (STEP_HZ / 2) < 3, 0), k as u64 * 20 + 1);
        w.last_end = None;
        w.step(audio.then_some(&au));
        if let Some((e, _)) = w.last_end {
            scenes += 1;
            if matches!(e, End::Dead | End::Boom) {
                early += 1;
            }
        }
    }
    println!(
        "audio {audio}: {scenes} scenes (mean {:.1} s), {early} cut short",
        15.0 * 60.0 / scenes as f32
    );
    (scenes, early)
}

#[test]
fn scenes_rarely_cut_short() {
    // Scenes that die out or boil over before their growth settles stay
    // rare, with and without (loud) audio.
    for audio in [false, true] {
        let (n, early) = scenes(audio);
        assert!(n >= STEP_HZ * 60 * 15 / life::world::SCENE_STEPS);
        assert!(early * 5 <= n, "too many scenes cut short");
    }
}
