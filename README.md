# lenia-matrix-rs

[Lenia](https://chakazul.github.io/lenia.html) artificial life on a 64×64 HUB75 LED panel, driven by an ESP32-S3 (Huidu HD-WF2) in `no_std` Rust.

- Core 0 runs the simulation: a 64×64 torus, convolution via f32 FFT.
- The world is a kaleidoscope: mirrored in both axes, so only one quadrant is computed for display.
- Core 1 renders psychedelic HSV colour (time, density, distance from the centre, growth), blending between steps, gamma and temporal dithering.
- Effects (swirl, radial warp, feedback trails) take turns in random combinations of none, one or two, every 30 s, morphing over 2 s.
- Sparkle: twinkling stars on the creatures, bursting on beats (comet streaks with trails), switched on or off at random every 15 s over whatever else runs.
- Palettes (natural, binary, thermal, duotone, posterize, complement) colour the finished picture, a new one every 20 s, fading over 2 s.
- With live audio from a WLED AudioSync sender (e.g. wled-audio-server-rs; WiFi credentials in `wifi.env`, see `wifi.env.example`), loudness, bass and beats drive the brightness, colours and effects.
- Hexagonal: the core (`src/life`) takes audio in and draws pixels out only through two ports (`src/life/ports.rs`), and the curator runs any simulation behind a third (`Field`, `src/life/world.rs`). The device plugs in WiFi AudioSync, the HUB75 framebuffer and the CPU Lenia; the desktop app plugs in the soundcard and a GPU field and renderer.
- A curator releases real creatures from Bert Chan's catalogue (Orbium, Kronium, Gyrorbium, …), in slow motion, and as soon as a world's growth settles releases the next species, several copies at once, into what is left of the last.

## Effects

The director runs one of these combinations at a time (None is the plain picture: colours, beat flashes and brightness still follow the music), switching every 30 s. Each clip runs 5 s at full strength to a steady 128 BPM beat (rendered with `cd tools/preview && cargo run --release -- combos`).

| None | Warp | Swirl | Trails |
|:---:|:---:|:---:|:---:|
| ![No effect](docs/media/none.gif) | ![Warp](docs/media/warp.gif) | ![Swirl](docs/media/swirl.gif) | ![Trails](docs/media/trails.gif) |
| **Warp + Trails** | **Swirl + Warp** | **Swirl + Trails** | **Sparkle** |
| ![Warp and trails](docs/media/warp-trails.gif) | ![Swirl and warp](docs/media/swirl-warp.gif) | ![Swirl and trails](docs/media/swirl-trails.gif) | ![Sparkle](docs/media/sparkle.gif) |

Sparkle is not one of the combinations: it comes and goes on its own (a coin toss every 15 s), over any of them.

## Palettes

The last layer: the director picks a new one every 20 s, out of step with the effects. The same scene in each (warp, 128 BPM; `cargo run --release -- palettes`):

| Natural | Binary | Thermal |
|:---:|:---:|:---:|
| ![Natural](docs/media/palette-natural.gif) | ![Binary](docs/media/palette-binary.gif) | ![Thermal](docs/media/palette-thermal.gif) |
| **Duotone** | **Posterize** | **Complement** |
| ![Duotone](docs/media/palette-duotone.gif) | ![Posterize](docs/media/palette-posterize.gif) | ![Complement](docs/media/palette-complement.gif) |

## Build and flash

    . ~/export-esp.sh
    cargo run --release

## Desktop app (Linux, GPU)

The same show full screen at 4K, reacting to the soundcard: the firmware's curator, director, effects and palettes, with the simulation and the drawing on the graphics card (wgpu, Vulkan). The world is 2048×2048 cells instead of 64×64, with the rule and the creatures scaled up to match, so the scenes play out as on the panel (same species, same scene lengths), shown as a giant LED wall: 256 round LEDs per screen height (about 8 pixels apart at 4K), one colour each. On a Radeon RX 9060 XT: 60 fps at 3840×2160, a Lenia step in 2-4 ms.

![The desktop app at 4K (a crop at full resolution)](docs/media/desktop-4k.jpg)

Needs `../wled-audio-server-rs` next to this repo (capture and analysis).

    cd tools/desktop
    cargo run --release              # whatever the computer is playing (monitor of the default output)
    cargo run --release -- choose    # pick an input from a list
    cargo run --release -- <input>   # an input by name
    cargo run --release -- record 180 lenia.mp4   # 3 min 4K video of the show with the music (ffmpeg with VAAPI)

F or F11 toggles full screen, Esc or Q quits.

## Preview on the desktop

    cd tools/preview
    cargo run --release              # out/lenia.gif + stills
    cargo run --release -- species   # how each species' scenes end
    cargo run --release -- combos    # the effect clips above
    cargo run --release -- palettes  # the palette clips above

## Credits

Creature patterns and parameters in `src/life/zoo.rs` come from Bert Chan's
[Lenia](https://github.com/Chakazul/Lenia) catalogue, Copyright (c) 2018 Bert Chan, MIT License.
