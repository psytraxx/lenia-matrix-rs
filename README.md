# lenia-matrix-rs

[Lenia](https://chakazul.github.io/lenia.html) artificial life on a 64×64 HUB75 LED panel, driven by an ESP32-S3 (Huidu HD-WF2) in `no_std` Rust.

- Core 0 runs the simulation: a 64×64 torus, convolution via f32 FFT.
- Core 1 renders: per-species palettes, blending between steps, gamma and temporal dithering.
- A curator releases real creatures from Bert Chan's catalogue (Orbium, Scutium, Kronium, Gyrorbium, …), watches them, and fades to the next species when a world dies, boils over, freezes or gets old.

## Build and flash

    . ~/export-esp.sh
    cargo run --release

## Preview on the desktop

    cd tools/preview
    cargo run --release              # out/lenia.gif + stills
    cargo run --release -- species   # how the curated species fare

## Credits

Creature patterns and parameters in `src/life/zoo.rs` come from Bert Chan's
[Lenia](https://github.com/Chakazul/Lenia) catalogue, Copyright (c) 2018 Bert Chan, MIT License.
