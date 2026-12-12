# lenia-matrix-rs

[Lenia](https://chakazul.github.io/lenia.html) artificial life on a 64×64 HUB75 LED panel, driven by an ESP32-S3 (Huidu HD-WF2) in `no_std` Rust.

- Core 0 runs the simulation: a 64×64 torus, convolution via f32 FFT.
- The world is a kaleidoscope: mirrored in both axes, so only one quadrant is computed for display.
- Core 1 renders psychedelic HSV colour (time, density, distance from the centre, growth), blending between steps, gamma and temporal dithering.
- Effects (swirl, radial warp, feedback trails) take turns in random combinations of one or two, every 30 s, morphing over 2 s.
- With live audio from a WLED AudioSync sender (e.g. wled-audio-server-rs; WiFi credentials in `wifi.env`, see `wifi.env.example`), loudness, bass and beats drive the brightness, colours and effects.
- A curator releases real creatures from Bert Chan's catalogue (Orbium, Kronium, Gyrorbium, …), in slow motion, and as soon as a world's growth settles releases the next species, several copies at once, into what is left of the last.

## Build and flash

    . ~/export-esp.sh
    cargo run --release

## Preview on the desktop

    cd tools/preview
    cargo run --release              # out/lenia.gif + stills
    cargo run --release -- species   # how each species' scenes end

## Credits

Creature patterns and parameters in `src/life/zoo.rs` come from Bert Chan's
[Lenia](https://github.com/Chakazul/Lenia) catalogue, Copyright (c) 2018 Bert Chan, MIT License.
