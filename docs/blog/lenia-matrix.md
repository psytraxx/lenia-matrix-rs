---
title: "Artificial life on a 64×64 LED panel: Lenia, a kaleidoscope, and a beat"
date: 2026-12-12
tags: [rust, esp32, embedded, cellular-automata, lenia, led-matrix, generative-art, claude-code]
summary: >
  How a weekend idea to put Conway's Game of Life on an LED panel turned into
  an audio-reactive, psychedelic kaleidoscope of Lenia creatures running on a
  microcontroller, built together with Claude Code.
---

<!--
Alternative titles:
- "Creatures that dance: Lenia on an ESP32"
- "From Game of Life to a living kaleidoscope"
- "4096 LEDs, two CPU cores and a beat"
-->

![Eighteen moments from three minutes of the panel, one every ten seconds](media/hero.png)

On my desk stands a 64×64 LED panel that is never the same twice. Soft,
glowing creatures hatch in the middle, grow, collide, split and fade away.
They swirl into kaleidoscopic patterns, and when music plays, they pulse
with the bass and flash on every beat. Nothing is pre-recorded: every frame
is computed live by a tiny microcontroller running a simulation of
artificial life.

This post covers how that happened. The first half is the story: no code
needed. The second half goes under the hood for the engineers, with real
numbers from a chip that has no operating system, no GPU and about half a
megabyte of RAM.

<video src="media/panel.mp4" poster="media/panel-poster.jpg" controls loop muted playsinline width="360"></video>

*The real panel, filmed on my desk.*

---

## Part 1: The story

### It started with the Game of Life

Every programmer meets John Conway's *Game of Life* at some point. A grid
of cells, each alive or dead, and three tiny rules about neighbours. From
that, gliders sail across the grid, oscillators blink and whole machines
assemble themselves. It is the classic demonstration that complex,
life-like behaviour can emerge from almost nothing.

I had an LED panel and wanted something alive on it, so the Game of Life
was the obvious start. But on a real panel it felt *digital*: cells pop on
and off, everything moves in hard, jerky steps. Fascinating to watch for a
minute, but not something you would hang on a wall.

### Then I found Lenia

What I wanted was the same idea, but smooth and organic. That is exactly
what **Lenia** is. In 2019 Bert Wang-Chak Chan published
[Lenia](https://chakazul.github.io/lenia.html), a *continuous* version of
the Game of Life: cells are not just alive or dead but anything in between,
time flows in small steps, and each cell feels its whole neighbourhood
through a soft ring instead of counting eight neighbours.

The result looks startlingly biological. Chan catalogued hundreds of
self-organising "creatures" with Latin names: *Orbium*, a little gliding
disc, *Gyrorbium*, which spins, *Kronium*, *Hexadentium* and many more.
His [catalogue](https://github.com/Chakazul/Lenia) is open (MIT licence),
so I could take the real parameters and patterns of real Lenia creatures and
put them on my panel. All credit for the creatures goes to him.

### The hardware

The display is a common 64×64 HUB75 LED panel: 4,096 RGB LEDs. It is
driven by an ESP32-S3 on a Huidu HD-WF2 controller board, a cheap chip with
two cores at 240 MHz and no operating system. The firmware is written in
Rust, without the standard library.

One core runs the simulation. The other turns the result into colours and
pushes them to the panel, around 78 times a second.

![The back of the panel: the HD-WF2 controller (blue, right) plugged into the HUB75 input via the grey ribbon cable, with the 5 V power leads in red and black.](media/board.jpg)

### A kaleidoscope, born from a performance limit

Lenia is heavy. Every step, every cell has to look at a whole ring of
neighbours. Then the picture has to be coloured, and later warped and
twisted by effects, all on a microcontroller.

The trick that saved me also became the signature look: **a kaleidoscope**.
I keep the world mirror-symmetric, seed creatures in one quarter only, and
let the mirrors do the rest. The renderer only has to colour one 32×32
quarter and copy it to the other three. A quarter of the work, four times
the beauty.

![Left: the one quarter that is actually drawn. Right: what the panel shows, mirrored four ways.](media/kaleidoscope.png)

### Making it interesting: many iterations

The first version was technically correct and, honestly, a bit boring.
Creatures would hatch, find a stable shape within a few seconds and then
sit there for minutes. What I loved was the *beginning*: the frantic growth
phase where shapes erupt, branch and collide.

So I spent most of the time tuning. A selection of what I tried:

- **Slow motion.** Running Lenia's clock three times slower stretches the
  exciting growth phase.
- **Fixed scene lengths**, first 12 seconds, then 3 seconds with hard cuts.
  Better, but blind: sometimes it cut in the middle of the best moment,
  sometimes it lingered on a dead one.
- **"Switch as soon as it gets boring."** The program measures how much the
  world still changes. When growth settles, the next species is released
  into what is left of the old world. Scenes now last as long as they are
  interesting: about five seconds on average.
- **Several seeds at once.** Up to three copies of a creature per quarter,
  at random spots, so growth fronts crash into each other. A "density
  budget" keeps the world from boiling over into noise.
- **Dead ends.** Morphing the rules mid-scene, a "shockwave" stirring the
  soup, constant re-seeding with random noise. They looked interesting on
  paper and boring on the panel, so they went.

### Adding music

A light show that ignores the music is half a light show. I already had a
small Rust program,
[wled-audio-server-rs](https://github.com/psytraxx/wled-audio-server-rs),
that listens to my PC's sound card, analyses it (loudness, bass, beats)
and broadcasts the result over WiFi in the format WLED lights use
(*AudioSync*). Now the panel listens too:

- **Loudness** sets the brightness: dim when it is quiet, bright when it is
  loud.
- **Each beat** flashes the panel and jumps the colours to a new hue.
- **The tempo of life itself** follows the music: louder means faster
  simulation.
- **Scene changes wait for the beat**, so new creatures hatch in time.

Without music, it falls back to its own calm rhythm.

<video src="media/lenia-excerpt.mp4" controls loop muted playsinline width="512"></video>

*25 seconds with the music it was reacting to (unmute for sound): watch
the flashes and hue jumps land on the beat.*

### Psychedelic layers

At psy-trance parties the visuals often *warp*: the whole projected scene
breathes and distorts like a field of vision on something stronger than
coffee. I wanted that.

**Warp came first.** The picture breathes like a lens, ripples flow
outward, the bass zooms in, and each beat sends a shockwave from the
centre to the edges. **Trails** followed: every frame leaves a glowing
afterimage that streams outward, faster with more bass. Then **swirl**,
where each quarter twists around its own centre, which with the mirrors
gives four vortices turning against each other.

Each effect was great alone and too much all at once. So a small
**director** picks a random combination every 30 seconds (none, one or two
effects) and crossfades between them over two seconds.

![Warp](../media/warp.gif) ![Swirl](../media/swirl.gif) ![Trails](../media/trails.gif)

*Warp, swirl and trails, each to a steady 128 BPM beat.*

![Warp and trails](../media/warp-trails.gif) ![Swirl and warp](../media/swirl-warp.gif) ![Swirl and trails](../media/swirl-trails.gif)

*The pairs: warp + trails, swirl + warp, swirl + trails.*

Next came **palettes**, a colour layer on top that the director cycles on
its own 20-second clock: the natural psychedelic colours, a heat camera
(*thermal*), a black-violet-cyan *duotone*, flat pop-art *posterize*, pure
*binary* black and white, and *complement*, which flips every colour to its
opposite. I also tried *invert* and *grey*. Invert turned out boring, and
grey looked just like binary, so both went.

![Natural](../media/palette-natural.gif) ![Thermal](../media/palette-thermal.gif) ![Duotone](../media/palette-duotone.gif)

![Binary](../media/palette-binary.gif) ![Posterize](../media/palette-posterize.gif) ![Complement](../media/palette-complement.gif)

*One scene in six palettes.*

The last layer is **sparkle**: little stars twinkling on the creatures,
bursting on every beat. With trails on, they turn into comets. Sparkle
switches itself on or off by coin toss every 15 seconds, over whatever else
is running. Three independent clocks (effects, palettes, sparkle) mean the
combinations keep surprising even me.

![Sparkle](../media/sparkle.gif)

---

## Part 2: Under the hood

From here on it gets technical. The source is on GitHub:
[psytraxx/lenia-matrix-rs](https://github.com/psytraxx/lenia-matrix-rs).

### Lenia in a paragraph

The world is a 64×64 torus of densities `A` in 0..1. Each step convolves
`A` with a ring-shaped kernel `K` (smooth bumps at radius `R`), giving the
"potential" `U = K ∗ A`. A growth function, a Gaussian bump centred on
`μ` with width `σ` and mapped to −1..+1, turns each `U` into a growth rate
`G`, and `A += G / T`, clipped to 0..1. Each species is just
`(R, T, μ, σ, ring heights)` plus an initial pattern, generated into
`zoo.rs` from Chan's `animals.json`. I scale creatures by 0.85 to fit the
kaleidoscope and multiply `T` by three for slow motion.

A convolution with a kernel of radius 10 to 18 cells over 4,096 cells is far
too slow done directly, so it happens in frequency space: FFT, multiply by the kernel's
precomputed spectrum, inverse FFT.

### Squeezing an MCU

The numbers below are all from the commit log.

- **Real-input FFT.** The density field is real, so its spectrum is
  Hermitian. Packing two real rows into one complex FFT and transforming
  only columns `0..=N/2` cuts a step from 256 line FFTs to 130. On my PC
  that took a step from 99 to 46 µs.
- **No `expf` in the hot loop.** The growth function needs `exp`, and on
  the S3 that hides a *software* float division per cell. A 1,024-entry
  interpolated lookup table replaces it.
- **Hot loops in IRAM.** `Lenia::step`, the FFT and the renderer live in
  instruction RAM, away from the flash cache they would otherwise fight
  over.
- **The 80 MHz surprise.** esp-hal starts the ESP32-S3 at 80 MHz by
  default. Asking for 240 MHz took a step from 23.8 to 7.9 ms and a frame
  from 15.3 to 5.1 ms. Always check your clock.
- **Tables per frame, not math per pixel.** The first warp did `sqrt`,
  `sin` and a division for every pixel and took 14 ms per frame (52 fps).
  The warp depends only on the distance from the centre, so I tabulate it
  once per frame over the radius, in quarter-cell steps, and look it up per
  pixel. With snapshot blending done once per frame and a cheaper mirror
  fold, the renderer settled at about 7–8 ms. The panel refreshes at
  155 Hz, so it gets a new frame every second refresh: 78 fps.

The mirror fold that maps any coordinate into the drawn quarter is the
whole kaleidoscope in four lines:

```rust
fn fold(v: i32) -> usize {
    let v = (v & (N as i32 - 1)) as usize; // wrap the torus (N is a power of two)
    if v >= Q { N - 1 - v } else { v }     // mirror at the centre line
}
```

### Two cores, no OS

The firmware uses [Embassy](https://embassy.dev), async Rust for embedded.
Core 0 steps the simulation at 50 Hz and publishes a snapshot (density and
growth of the drawn quarter, as `u16`/`i8`). Core 1 runs the HUB75 DMA loop
and the renderer. The cores hand snapshots over with `Signal`s that are
polled with `try_take` rather than awaited, so neither core ever waits on
the other.

Because the simulation runs at 50 Hz and the panel at 78 fps, the renderer
blends the last two snapshots by how far it is into the current step.
Motion looks smoother than the simulation rate. Colours go through gamma
correction and temporal dithering onto the panel's 6 bit planes, so
gradients look close to 8-bit. Brightness is set with the panel's output-
enable window instead of scaling colours, which keeps every colour level
usable.

### The curator

The "switch when it gets boring" logic lives in `world.rs`:

- Every half second it compares the world with a reference copy. If less
  than 10% has changed relative to the creature's mass, the scene has
  *settled*. A 12-second cap is only a safety net.
- The next species is released into half of the old world. Up to three
  copies go to random spots in the quarter, as long as they fit a density
  budget of 15%.
- Starts that die out or boil over within a second are retried on a clean
  world.
- With music, a settled scene waits up to a second for the next beat.

A test runs 15 simulated minutes with and without a synthetic loud beat
and checks that scenes ending early stay rare. In the last run: 177 scenes
with a mean of 5.1 seconds, 7 cut short.

### Effects that keep the symmetry

Anything that breaks the mirror symmetry would ruin the kaleidoscope, so
every effect works with distances from a centre:

- **Warp** moves each pixel along its ray from the panel centre by an
  amount that depends only on the radius: a breathing lens, outward
  ripples, a bass zoom and a beat shockwave three cells deep crossing the
  panel in 600 ms.
- **Swirl** rotates around each *quarter's* centre (a cos/sin table over
  that radius). Mirrored, that makes four vortices turning alternately.
- **Trails** keep the previous frame, sample it slightly nearer the centre
  so it streams outward, fade it and keep it wherever it is brighter than
  the new picture.
- **Sparkle** is stateless: whether a cell twinkles right now is a hash of
  its position and the current twinkle period. No particle list, about
  5,000 integer hashes per frame.
- **Palettes** come last, after the trails have been stored, so a palette
  never feeds back into the next frame.

Each effect takes a strength from 0 to 1, and the director just moves
those strengths. A new effect is a field in `Mix` plus a render stage, and
a new palette is one enum arm:

```rust
pub enum Palette { Natural, Binary, Thermal, Duotone, Posterize, Complement }

impl Palette {
    pub fn apply(self, p: Px) -> Px { /* one match arm each */ }
}
```

### Ports and adapters

Halfway through, the code got a proper shape: hexagonal architecture.
The core (simulation, renderer, effects) knows nothing about WiFi or
panels. It takes audio in and puts pixels out through two small traits:

```rust
pub trait AudioIn {
    fn audio(&self, now_ms: u64) -> Option<Audio>;
}

pub trait Canvas {
    const PROFILE: Profile; // gamma and bit depth of this display
    fn set(&mut self, x: i32, y: i32, c: Rgb888);
}
```

```
   WiFi AudioSync ──► AudioIn ┐                  ┌─► Canvas ──► HUB75 panel
   (or silence,               ├─► core: Lenia,   │              (gamma 2.0, 6 bits)
    or a test beat)  ─────────┘   curator,       └─► Canvas ──► GIF / PNG
                                  renderer,                     (gamma 1.0, 8 bits)
                                  effects
```

The same core builds for the microcontroller and for my PC. A preview tool
on the PC runs the identical simulation and renderer to make every GIF in
this post, and it runs the tests. The `Profile` matters: LEDs are linear,
so the panel needs a gamma of 2.0. A monitor already applies its own
gamma, so the same picture there uses 1.0.

### Building it with Claude Code

I built this project together with
[Claude Code](https://claude.com/claude-code), Anthropic's coding agent,
running in my editor. It wrote the code, flashed the board, read the serial
log and reported back. Our conversation was mostly short sentences from
me:

> "show me option 2" · "stash it - show me option 3" · "this is perfect -
> should be in main" · "invert is boring"

That loop is what made the tuning phase possible. I would describe a
feeling ("too fast and then stable for too long", "it was more attractive
with the hard cuts"). Claude turned it into a concrete change, flashed it,
and checked the step and render times on the device before I even looked
up. Ideas were cheap to try and cheap to throw away, so I tried far more
of them than I would have alone. Branches came and went, and the stash
filled up and got dropped.

Measurements drove the engineering decisions: the 80 MHz discovery and the
per-radius tables. Claude also kept the codebase disciplined. It refused to leave dead
"feature switch" paths around, kept the WiFi password out of git, and
checked the history before the repo went public.

What stayed with me was taste. Whether something is beautiful, boring or
"a true psychedelic experience" is not a metric. Every effect, palette and
timing here survived because I looked at the panel and liked it.

Two days, about two dozen commits, from an empty folder to this.

### Links

- Code: [github.com/psytraxx/lenia-matrix-rs](https://github.com/psytraxx/lenia-matrix-rs)
- Audio sender: [github.com/psytraxx/wled-audio-server-rs](https://github.com/psytraxx/wled-audio-server-rs)
- Lenia: [Bert Chan's site](https://chakazul.github.io/lenia.html),
  paper ["Lenia — Biology of Artificial Life"](https://arxiv.org/abs/1812.05433)
  (Complex Systems, 2019), [catalogue](https://github.com/Chakazul/Lenia) (MIT)
