//! Desktop preview of the Lenia matrix: runs the exact firmware simulation
//! and renderer, and writes what the panel would show to `out/`.
//!
//!     cargo run --release                  # out/lenia.gif + stills
//!     cargo run --release -- gif <species> # out/<species>.gif, 60 s
//!     cargo run --release -- explore       # rate species / candidates
//!     cargo run --release -- bench         # step time on this machine
//!
//! Frames show the panel's 6-bit dithered levels at full brightness (the
//! device dims via the OE window), drawn as round LED dots.

#[path = "../../../src/life/mod.rs"]
#[allow(dead_code)]
mod life;

use std::fs::{self, File};
use std::io::BufWriter;
use std::time::Instant;

use embedded_graphics::pixelcolor::{Rgb888, RgbColor};
use life::canvas::Canvas;
use life::render::{Renderer, Snapshot};
use life::species::active;
use life::world::{End, World};
use life::zoo::ZOO;
use life::{N, STEP_HZ};

const PLANES: u32 = 6;
const LED: usize = 5; // screen pixels per LED
const IMG: usize = N * LED;

struct Img(Vec<u8>);

impl Canvas for Img {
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
/// blending between steps like the device. Calls `frame` for each image.
fn run(world: &mut World, secs: u32, fps: u32, mut frame: impl FnMut(u32, &[u8])) {
    let mut r = Renderer::new(PLANES);
    let mut prev = Box::new(Snapshot::EMPTY);
    let mut cur = Box::new(Snapshot::EMPTY);
    world.snapshot(&mut cur);
    let mut steps = 0u64;
    let mut img = Img(vec![0; IMG * IMG * 3]);
    for f in 0..secs * fps {
        // Simulation time at this frame, in steps (fractional part blends).
        let t_steps = f as u64 * STEP_HZ as u64 * 256 / fps as u64;
        while (steps + 1) * 256 <= t_steps {
            world.step();
            steps += 1;
            std::mem::swap(&mut prev, &mut cur);
            world.snapshot(&mut cur);
        }
        let t = (t_steps - steps * 256) as u32;
        r.render(&prev, &cur, t, f as u64 * 1000 / fps as u64, &mut img);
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

fn new_world(seed: u32, pinned: Option<usize>, custom: Option<usize>) -> Box<World> {
    let mut w = Box::new(World::EMPTY);
    w.pinned = pinned;
    w.custom = custom;
    w.start(seed);
    w
}

/// Circular centre of mass on the torus.
fn centre(a: &[f32]) -> (f32, f32) {
    let (mut sx, mut cx, mut sy, mut cy) = (0f32, 0f32, 0f32, 0f32);
    for y in 0..N {
        for x in 0..N {
            let v = a[y * N + x];
            let (tx, ty) = (x as f32 / N as f32 * std::f32::consts::TAU, y as f32 / N as f32 * std::f32::consts::TAU);
            sx += v * tx.sin();
            cx += v * tx.cos();
            sy += v * ty.sin();
            cy += v * ty.cos();
        }
    }
    let wrap = |s: f32, c: f32| (s.atan2(c) / std::f32::consts::TAU * N as f32).rem_euclid(N as f32);
    (wrap(sx, cx), wrap(sy, cy))
}

/// One catalogue creature, alone, for up to `MAX_AGE` per life.
struct Rating {
    lives: u32,
    survived: u32,
    /// Mean of how far the centre travels per minute.
    travel: f32,
    /// Mean |ΔA| per step.
    motion: f32,
    ends: String,
}

fn rate(pinned: usize, custom: Option<usize>, lives: u32) -> Rating {
    let max = life::world::MAX_AGE;
    let mut r = Rating { lives, survived: 0, travel: 0.0, motion: 0.0, ends: String::new() };
    let mut minutes = 0;
    let mut steps = 0;
    for seed in 0..lives {
        let mut w = new_world(seed * 7919 + 1, Some(pinned), custom);
        let mut last = centre(&w.lenia.a);
        let mut end = None;
        for age in 1..=max {
            w.last_end = None;
            w.step();
            steps += 1;
            r.motion += w.last_stats.motion;
            if age % (STEP_HZ * 60) == 0 {
                let c = centre(&w.lenia.a);
                let d = |a: f32, b: f32| ((a - b + 96.0).rem_euclid(64.0) - 32.0).abs();
                r.travel += d(c.0, last.0).hypot(d(c.1, last.1));
                minutes += 1;
                last = c;
            }
            if let Some((e, _)) = w.last_end
                && e != End::Old
            {
                end = Some((e, age));
                break;
            }
        }
        match end {
            None => r.survived += 1,
            Some((e, age)) => r.ends += &format!(" {e:?}@{}s", age / STEP_HZ),
        }
    }
    r.travel /= minutes.max(1) as f32;
    r.motion /= steps.max(1) as f32;
    r
}

fn explore() {
    let lives = 3;
    let ratings: Vec<(usize, Rating)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..ZOO.len()).map(|i| s.spawn(move || (i, rate(0, Some(i), lives)))).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for (i, r) in &ratings {
        let c = &ZOO[*i];
        println!(
            "{:>8} {:<36} R{:<4} survived {}/{} travel {:5.1}/min motion {:6.2}{}",
            c.code, c.name, c.params.r, r.survived, r.lives, r.travel, r.motion, r.ends
        );
    }
}

/// Rates the curated species as the curator runs them (with their copies).
fn explore_species() {
    let ratings: Vec<(usize, Rating)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..active().len()).map(|i| s.spawn(move || (i, rate(i, None, 6)))).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for (i, r) in &ratings {
        println!(
            "{:>6} x{} survived {}/{} travel {:5.1}/min motion {:6.2}{}",
            active()[*i].code, active()[*i].copies, r.survived, r.lives, r.travel, r.motion, r.ends
        );
    }
}

fn bench() {
    let mut w = new_world(1, None, None);
    let n = 500;
    let t = Instant::now();
    for _ in 0..n {
        w.step();
    }
    println!("{:.1} µs/step", t.elapsed().as_secs_f64() * 1e6 / n as f64);
}

fn main() {
    fs::create_dir_all("out").unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("explore") => explore(),
        Some("species") => explore_species(),
        Some("bench") => bench(),
        Some("frames") => {
            // Frames every 0.5 s from 9 to 18 s (first transition in seed 9).
            fs::create_dir_all("out/frames").unwrap();
            let mut w = new_world(9, None, None);
            run(&mut w, 18, 2, |f, rgb| {
                if f >= 18 {
                    write_png(&format!("out/frames/{:03}.png", f * 5), rgb);
                }
            });
        }
        Some("gallery") => {
            // Each curated species with its palette, $AT s in (default 30).
            fs::create_dir_all("out/gallery").unwrap();
            std::thread::scope(|s| {
                for (i, sp) in active().iter().enumerate() {
                    s.spawn(move || {
                        let mut w = new_world(3, Some(i), None);
                        let at = std::env::var("AT").ok().and_then(|v| v.parse().ok()).unwrap_or(30u32);
                        run(&mut w, at, 1, |f, rgb| {
                            if f == at - 1 {
                                write_png(&format!("out/gallery/{i:02}_{}.png", sp.code), rgb);
                            }
                        });
                    });
                }
            });
        }
        Some("sheet") => {
            // One still per catalogue creature after 60 s alone, plus a
            // second one 0.4 s later to see motion blur; for picking species.
            fs::create_dir_all("out/sheet").unwrap();
            std::thread::scope(|s| {
                for (i, c) in ZOO.iter().enumerate() {
                    s.spawn(move || {
                        let mut w = new_world(1, Some(0), Some(i));
                        run(&mut w, 60, 1, |f, rgb| {
                            if f == 59 {
                                write_png(&format!("out/sheet/{}.png", c.code.replace(['+', '#'], "p")), rgb);
                            }
                        });
                    });
                }
            });
        }
        Some("gif") => {
            let name = args.get(1).expect("species name");
            let i = active().iter().position(|s| s.code == name).expect("no such species");
            let mut w = new_world(1, Some(i), None);
            gif(&format!("out/{name}.gif"), &mut w, 60, 15);
        }
        _ => {
            let mut w = new_world(0x1EA1A, None, None);
            gif("out/lenia.gif", &mut w, 40, 15);
            let mut w = new_world(0x1EA1A, None, None);
            run(&mut w, 240, 1, |f, rgb| {
                if f % 20 == 0 {
                    write_png(&format!("out/still_{:03}s.png", f), rgb);
                }
            });
            println!("wrote stills");
        }
    }
}


#[test]
fn blend_transitions() {
    // How blended starts fare: lives started into the old world vs the
    // ones that failed at once and were retried clean.
    let mut w = new_world(9, None, None);
    let mut lives = Vec::new();
    for _ in 0..(STEP_HZ * 60 * 15) {
        w.last_end = None;
        w.step();
        if let Some((e, age)) = w.last_end {
            lives.push(format!("{e:?}@{}s", age / STEP_HZ));
        }
    }
    println!("RETAIN {}: blended {} duds {} | {}", life::world::RETAIN, w.blended, w.blended_duds, lives.join(" "));
    assert!(w.blended >= 10, "too few transitions in 15 min");
    assert!(w.blended_duds * 5 <= w.blended, "most blended starts should take");
}
