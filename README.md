# lenia-matrix-rs

[Lenia](https://chakazul.github.io/lenia.html) artificial life on a 64×64 HUB75 LED panel, driven by an ESP32-S3 (Huidu HD-WF2) in `no_std` Rust.

- Core 0 runs the simulation: a 64×64 torus, convolution via f32 FFT.
- The world is a kaleidoscope: mirrored in both axes, so only one quadrant is computed for display.
- Core 1 renders psychedelic HSV colour (time, density, distance from the centre, growth), blending between steps, gamma and temporal dithering.
- Effects (swirl, radial warp, feedback trails, swish spin blur, red/cyan anaglyph double vision, tunnel, six-fold kaleidoscope, beat chase, neon outlines, slit-scan) take turns in random combinations of none, one or two, every 30 s, morphing over 2 s.
- Sparkle: twinkling stars on the creatures, bursting on beats (comet streaks with trails), switched on or off at random every 15 s over whatever else runs.
- Palettes (natural, binary, thermal, duotone, posterize, complement, blacklight, circuit) colour the finished picture, a new one every 20 s, fading over 2 s.
- Symbols (om, lotus, eye, hamsa, dragon head, galaxy vortex; some from photos) surface every 30 s for 6 s: inside the symbol the brightness flips, so it glows in a vivid colour opposite the scene's hue and the creatures cut through it.
- With live audio from a WLED AudioSync sender (e.g. wled-audio-server-rs; WiFi credentials in `wifi.env`, see `wifi.env.example`), loudness, bass and beats drive the brightness, colours and effects.
- Without its home network (credentials in `wifi.env`, see `wifi.env.example`) in range, the board opens its own open WiFi network `lenia` at 192.168.4.1 and hands out addresses, so a phone or laptop can join and stream AudioSync to port 11988. Android asks whether to stay on a network without internet: say yes. After 2 minutes with nobody on it, the board looks for the home network again.
- On either network the board is `lenia.local` (mDNS, also registered with the router as `lenia`). http://lenia.local/ is the [control page](#control-page).
- Hexagonal: the core (`src/life`) takes audio in and draws pixels out only through two ports (`src/life/ports.rs`). The device plugs in WiFi AudioSync and the HUB75 framebuffer; the desktop app plugs in the soundcard and a window.
- A curator releases real creatures from Bert Chan's catalogue (Orbium, Kronium, Gyrorbium, …), in slow motion, and as soon as a world's growth settles releases the next species, several copies at once, into what is left of the last.

## Effects

The director runs one of these combinations at a time (None is the plain picture: colours, beat flashes and brightness still follow the music), switching every 30 s. Each clip runs 5 s at full strength to a steady 128 BPM beat (rendered with `cd tools/preview && cargo run --release -- combos`).

| None | Warp | Swirl | Trails |
|:---:|:---:|:---:|:---:|
| ![No effect](docs/media/none.gif) | ![Warp](docs/media/warp.gif) | ![Swirl](docs/media/swirl.gif) | ![Trails](docs/media/trails.gif) |
| **Warp + Trails** | **Swirl + Warp** | **Swirl + Trails** | **Sparkle** |
| ![Warp and trails](docs/media/warp-trails.gif) | ![Swirl and warp](docs/media/swirl-warp.gif) | ![Swirl and trails](docs/media/swirl-trails.gif) | ![Sparkle](docs/media/sparkle.gif) |
| **Swish** | **Swirl + Swish** | **Anaglyph** | **Tunnel** |
| ![Swish](docs/media/swish.gif) | ![Swirl and swish](docs/media/swirl-swish.gif) | ![Anaglyph](docs/media/anaglyph.gif) | ![Tunnel](docs/media/tunnel.gif) |
| **Kaleido** | **Chase** | **Neon** | **Slitscan** |
| ![Kaleido](docs/media/kaleido.gif) | ![Chase](docs/media/chase.gif) | ![Neon](docs/media/neon.gif) | ![Slitscan](docs/media/slitscan.gif) |
| **Tunnel + Trails** | | | |
| ![Tunnel and trails](docs/media/tunnel-trails.gif) | | | |

Swish smears the picture along circles about the centre into light streaks that swing like a pendulum and whoosh on the beat; anaglyph pulls red and cyan copies apart sideways, like 3D glasses, swinging slowly so they trade sides, further on bass and beats. Tunnel flies through a tube whose wall is the world; kaleido folds the picture into a turning six-pointed star; chase lights up square rings to the beat like an LED wall, the creatures cut out of them; neon leaves only the creatures' outlines, in running rainbow rings; slitscan shows older moments the further out you look, so beats and creatures travel outward as rings. Every effect moves on its own clock too, so all of them stay alive without music. Sparkle is not one of the combinations: it comes and goes on its own (a coin toss every 15 s), over any of them.

## Palettes

The last layer: the director picks a new one every 20 s, out of step with the effects. The same scene in each (warp, 128 BPM; `cargo run --release -- palettes`):

| Natural | Binary | Thermal |
|:---:|:---:|:---:|
| ![Natural](docs/media/palette-natural.gif) | ![Binary](docs/media/palette-binary.gif) | ![Thermal](docs/media/palette-thermal.gif) |
| **Duotone** | **Posterize** | **Complement** |
| ![Duotone](docs/media/palette-duotone.gif) | ![Posterize](docs/media/palette-posterize.gif) | ![Complement](docs/media/palette-complement.gif) |
| **Blacklight** | **Circuit** | |
| ![Blacklight](docs/media/palette-blacklight.gif) | ![Circuit](docs/media/palette-circuit.gif) | |

## Symbols

A layer of its own, over everything else: every 30 s one surfaces (a different one each time), holds for 6 s and fades away. It isn't drawn on top: inside the symbol the brightness flips, up to 85 %, in one saturated colour opposite the scene's hue on the colour wheel (it drifts with the scene and jumps with it on the beat), so the symbol glows where the world is dark and the creatures cut dark holes through it. It breathes slowly and brightens on the beat. Each at full strength over the plain picture (`cargo run --release -- symbols`):

| Om | Lotus | Eye | Hamsa |
|:---:|:---:|:---:|:---:|
| ![Om](docs/media/symbol-om.gif) | ![Lotus](docs/media/symbol-lotus.gif) | ![Eye](docs/media/symbol-eye.gif) | ![Hamsa](docs/media/symbol-hamsa.gif) |
| **Dragon head** | **Vortex** | | |
| ![Dragon head](docs/media/symbol-dragonface.gif) | ![Vortex](docs/media/symbol-vortex.gif) | | |

The masks in `src/life/symbols.rs` are generated (`python3 tools/symbols/gen_symbols.py > src/life/symbols.rs`, needs Pillow, numpy and the Noto fonts): from fonts, or from photos in `tools/symbols/photos/` turned into soft greyscale masks.

## Control page

http://lenia.local/, for a phone or a desktop browser. Whatever is set there holds until its Auto button hands it back to the show.

- **Looks**: ready-made combinations of effects and palette. Save this look keeps the present one, in this browser only.
- **Effects**: up to two at a time; a third takes the place of the one picked first. Sparkle goes on top of any. **Palette** and **Symbol**: pick one.
- **Brightness**, and at the top **Music** (react to it, or run as in silence) and **Freeze**, which holds the picture still.
- **Pads**, at the bottom: trails, kaleido, a symbol or blackout for as long as they are held.
- **Console**: the serial log, live (the last 8 KB kept).

The page uses a small HTTP API, described in `src/net/api.rs`. For example `curl -X POST 'http://lenia.local/set?effects=6,8&palette=7'`.

## Build and flash

Needs Xtensa Rust 1.100 under the name `rust-toolchain.toml` gives it, next to any other `esp` toolchain:

    espup install -a esp-1.100 -v 1.100.0.0 -t esp32s3

Then:

    . ~/export-esp.sh
    cargo run --release

## Desktop app (Linux)

The same show in a window, reacting to the soundcard. Needs `../wled-audio-server-rs` next to this repo (capture and analysis).

    cd tools/desktop
    cargo run --release              # whatever the computer is playing (monitor of the default output)
    cargo run --release -- choose    # pick an input from a list
    cargo run --release -- <input>   # an input by name
    cargo run --release -- record 180 lenia.mp4   # 3 min video of the show with the music (needs ffmpeg)

## Preview on the desktop

    cd tools/preview
    cargo run --release              # out/lenia.gif + stills
    cargo run --release -- species   # how each species' scenes end
    cargo run --release -- combos    # the effect clips above
    cargo run --release -- palettes  # the palette clips above
    cargo run --release -- symbols   # the symbol clips above
    cargo run --release -- page      # the control page's looks and pictures

## Credits

Creature patterns and parameters in `src/life/zoo.rs` come from Bert Chan's
[Lenia](https://github.com/Chakazul/Lenia) catalogue, Copyright (c) 2018 Bert Chan, MIT License.

The symbol masks in `src/life/symbols.rs` are drawn from the [Noto](https://notofonts.github.io/) fonts (the om, Noto Sans Devanagari: SIL Open Font License) or made from photos in `tools/symbols/photos/`, from Wikimedia Commons:

- Eye: [A woman's eye](https://commons.wikimedia.org/wiki/File:A_woman%27s_eye.JPG) by Petar Milošević, [CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/): the eye mask in `src/life/symbols.rs`, made from it, is shared under the same licence
- Lotus: [Lotus flower](https://commons.wikimedia.org/wiki/File:Lotus_flower_(978659).jpg) by Hong Zhang, CC0
- Vortex: [Messier 51](https://commons.wikimedia.org/wiki/File:Messier51_sRGB.jpg) by NASA and ESA, public domain
- Hamsa: [Khamsa pendant](https://commons.wikimedia.org/wiki/File:Khamsa_pendant.jpg) by Leandros, public domain
- Dragon head: [Dragon Head from New Statue at Shaolin Temple](https://commons.wikimedia.org/wiki/File:Dragon_Head_from_New_Statue_at_Shaolin_Temple_(48840540187).jpg) by Gary Todd, public domain
