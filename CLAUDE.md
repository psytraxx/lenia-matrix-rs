# lenia-matrix-rs

Lenia (continuous cellular automaton, Bert Chan 2019) on an ESP32-S3 + 64×64 HUB75 panel (Huidu HD-WF2), Rust `no_std`, Embassy, esp-hal, esp-hub75. Display setup derived from `~/workspace/xmas-matrix-rs`.

- `src/main.rs`: init; `sim_task` on core 0 steps the world at `STEP_HZ`; hub75 + display tasks on core 1.
- `src/display/`: DMA swap loop, blending the last two snapshots by step phase, the framebuffer `Canvas` (gamma 2.0, 6 planes).
- `src/life/`: the core, hardware-agnostic: must build on host too (no `crate::` paths, no esp crates; math via `util.rs` → `libm`). Audio in and pixels out only through the ports in `ports.rs` (`AudioIn`, `Canvas`); adapters live with each front end. `show.rs` (`Show` = renderer + director) draws a frame.
  - `lenia.rs` the simulation (FFT convolution), `world.rs` the curator (scenes end when growth settles, next species released into the old world), `species.rs` the species list.
  - The world is a kaleidoscope: only the top-left `Q`×`Q` quadrant is simulated and rendered, then mirrored.
  - `render/` one file per effect, each scaled by a strength 0..1, wired into `Renderer::render`. Helpers stay `#[inline(always)]` so they run inside `render` in IRAM; no trait objects. Whole-buffer passes (`neon.rs`, `chase.rs`, `past.rs`) are `#[inline(never)]` and stay in flash: IRAM comes out of the same RAM as the main stack. `kaleido.rs` and, last, `symbol.rs` run on the whole panel (they aren't mirror-symmetric).
  - `effects.rs` the `Director` (which combo, palette, sparkle, symbol, when); pins in `Controls` override it. New effect = a `Mix` field + a file in `render/`; new switching rules only touch `Director`. `palette.rs`: new palette = an enum arm + its entry in `PALETTES`.
  - `symbols.rs` and `zoo.rs` are GENERATED (`tools/symbols/gen_symbols.py`, `tools/zoo/gen_zoo.py`): don't edit by hand; new symbol = an entry in the script.
- `src/net/`: WiFi (station, or open AP `lenia` with DHCP, DNS and a captive portal when the home network fails), AudioSync receiver (`NetAudio`), mDNS `lenia.local`, web page + API (`web.rs`, `api.rs`, `pages/index.html`). Credentials from gitignored `wifi.env`.
- `src/control.rs`: what the web page set, shared by both cores. `src/console.rs`: serial + the ring buffer the web console reads.
- `tools/desktop/`: Linux app (soundcard audio, window or `-- record` to mp4). Binary in `target/x86_64-unknown-linux-gnu/release/`.
- `tools/preview/`: host crate that `#[path]`-includes `src/life`: GIFs, stills, `-- species` (how each species' scenes end), `-- bench`, `-- combos` / `-- palettes` / `-- symbols` (README clips in `docs/media/`). Also runs the `#[cfg(test)]` tests.

Build: `. ~/export-esp.sh && cargo build --release` (toolchain `esp-1.100` from `rust-toolchain.toml`, CI installs the same; Xtensa Rust ≥ 1.99 hung xtensa-lx-rt 0.23 at boot, so flash-test any toolchain or esp-crate bump before merging); clippy with `-D warnings` runs in CI. Test/preview: `cd tools/preview && cargo test --release && cargo run --release`.

Display lessons (from xmas-matrix-rs): dim via the framebuffer OE window (`set_brightness`), never by scaling colours; `reverse-row-order` avoids a mid-panel ghost line; 6 planes @ 20 MHz is proven on this panel.

Conventions: animation pacing is time-based (`STEP_HZ`, blend by elapsed µs). Large state lives in statics (`ConstStaticCell`), built with `const EMPTY` values and initialised in place (`World::start`, `Lenia::configure`, `Renderer::start`), never on task stacks: the main stack is only the RAM the statics leave, so even a temporary 24 KB framebuffer overflowed it. Cross-core handoff (`Signal`) is polled with `try_take`, not awaited. Print with `crate::console::println`, never `esp_println` directly.

When changing species: run `-- species` and keep full scenes high. Keep only the current behaviour: no feature switches or dead alternative paths.
