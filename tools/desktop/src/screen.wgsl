// The finished picture on the screen: the quadrant mirrored into the whole
// world (and on past its edges, like the torus it is), centred, a panel
// as high as the screen, shown as an LED wall (LEDS per panel cell each
// way: round dots of one colour each, a faint glow between them); then the
// palette, and what the display profile asks for (dark channels off;
// dithered to 8 bits).

struct Screen {
    // width, height, pixels per panel cell, frame number
    size: vec4<f32>,
    // palette from, palette to, fade 0..1
    tint: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Screen;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var mirror: sampler;
// One 64³ colour cube per palette, stacked along z.
@group(0) @binding(3) var palettes: texture_3d<f32>;
@group(0) @binding(4) var clamped: sampler;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

fn palette(c: vec3<f32>, k: f32) -> vec3<f32> {
    let n = f32(LUT);
    let t = (c * (n - 1.0) + 0.5) / n;
    return textureSampleLevel(palettes, clamped, vec3(t.xy, (k + t.z) / f32(PALETTES)), 0.0).rgb;
}

fn hash(x0: u32) -> u32 {
    var x = x0;
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = (f32(N) - 1.0) / 2.0 + (pos.xy - u.size.xy / 2.0) / u.size.z;
    // The LED this pixel belongs to, and how far from its centre (in LED
    // pitches).
    let l = (p + 0.5) * LEDS - 0.5;
    let led = round(l);
    let d = length(l - led);
    let edge = 0.5 * LEDS / u.size.z;
    let light = 1.0 - smoothstep(DOT / 2.0 - edge, DOT / 2.0 + edge, d) + GLOW * exp(-d * d / 0.18);
    var c = textureSampleLevel(picture, mirror, (led + 0.5) / (LEDS * f32(Q)), 0.0).rgb;
    c = mix(palette(c, u.tint.x), palette(c, u.tint.y), u.tint.z);
    c = select(c, vec3(0.0), c * 255.0 < vec3(f32(DARK))) * min(light, 1.0);
    let px = vec2<u32>(pos.xy);
    let noise = f32(hash(px.x ^ hash(px.y ^ hash(u32(u.size.w)))) & 255u) / 256.0 - 0.5;
    return vec4(c + noise / 255.0, 1.0);
}
