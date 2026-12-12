// The picture of the top-left quadrant, as render.rs draws it for the
// panel: colour from density, growth and distance from the centre, then
// swirl, warp, sparkle and the trail feedback. Positions are in panel cells
// (the constants are render.rs's, prepended by show.rs); each texel of the
// output is a fraction of a cell, so the picture is as fine as the field.
// The per-frame values come from render::Pulse, as on the device.

struct Look {
    // hue0, hue per cell, gain (0..1), blend between the snapshots (0..1)
    hue: vec4<f32>,
    // lens, ripple depth, ripple phase, beat front
    warp: vec4<f32>,
    // beat push, swirl twist, trail zoom, trail fade (0..1)
    more: vec4<f32>,
    // sparkle (0..1)
    spark: vec4<f32>,
    // now in ms (wrapping), sparkle chance of 256
    ints: vec4<u32>,
}

@group(0) @binding(0) var<uniform> u: Look;
@group(0) @binding(1) var prev: texture_2d<f32>;
@group(0) @binding(2) var cur: texture_2d<f32>;
@group(0) @binding(3) var trail: texture_2d<f32>;
// Mirrored repeat: the world wraps and mirrors at the centre lines, which
// is exactly how a quadrant texture repeats.
@group(0) @binding(4) var mirror: sampler;
@group(0) @binding(5) var next: texture_storage_2d<rgba16float, write>;

const C: f32 = (f32(N) - 1.0) / 2.0;
const CQ: f32 = (f32(Q) - 1.0) / 2.0;

fn uv(p: vec2<f32>) -> vec2<f32> {
    return (p + 0.5) / f32(Q);
}

// Density (0..255) and growth (-127..127) at `p`, between the steps.
fn field(p: vec2<f32>) -> vec2<f32> {
    let a = textureSampleLevel(prev, mirror, uv(p), 0.0).xy;
    let b = textureSampleLevel(cur, mirror, uv(p), 0.0).xy;
    let v = mix(a, b, u.hue.w);
    return vec2(v.x * 255.0, v.y * 127.0);
}

// h in HUE units, s and v in 0..255.
fn hsv(h: f32, s: f32, v: f32) -> vec3<f32> {
    let hh = (h - floor(h / f32(HUE)) * f32(HUE)) / 256.0;
    let sector = floor(hh);
    let f = hh - sector;
    let sv = s / 255.0;
    let vv = v / 255.0;
    let p = vv * (1.0 - sv);
    let q = vv * (1.0 - sv * f);
    let t = vv * (1.0 - sv * (1.0 - f));
    switch u32(sector) {
        case 0u: { return vec3(vv, t, p); }
        case 1u: { return vec3(q, vv, p); }
        case 2u: { return vec3(p, vv, t); }
        case 3u: { return vec3(p, q, vv); }
        case 4u: { return vec3(t, p, vv); }
        default: { return vec3(vv, p, q); }
    }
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

// A panel coordinate into the quadrant (wrap, then mirror).
fn fold(v: i32) -> i32 {
    let w = v & (N - 1);
    return select(w, N - 1 - w, w >= Q);
}

// How brightly the panel cell (x, y) twinkles now, 0..1.
fn twinkle(x: i32, y: i32) -> f32 {
    if floor(field(vec2(f32(x), f32(y))).x) <= f32(SPARKLE_MIN) {
        return 0.0;
    }
    let i = u32(y * Q + x);
    let tt = u.ints.x + hash(i) % TWINKLE_MS;
    if (hash(i ^ ((tt / TWINKLE_MS) * 0x9e3779b9u)) & 255u) >= u.ints.y {
        return 0.0;
    }
    let b = 255 - abs(i32((tt % TWINKLE_MS) * 510u / TWINKLE_MS) - 255);
    return f32((b * b) >> 8u) / 255.0;
}

// A star at offset d (cells) from its centre: a round core and a cross whose
// arms reach 1/SPARKLE_ARM of the core at the next cell.
fn star(d: vec2<f32>) -> f32 {
    let core = exp(-dot(d, d) / (2.0 * 0.22 * 0.22));
    let reach = 1.0 / (1.0 - 1.0 / f32(SPARKLE_ARM));
    let ax = max(1.0 - abs(d.x) / reach, 0.0) * exp(-d.y * d.y / (2.0 * 0.06 * 0.06));
    let ay = max(1.0 - abs(d.y) / reach, 0.0) * exp(-d.x * d.x / (2.0 * 0.06 * 0.06));
    return max(core, max(ax, ay));
}

@compute @workgroup_size(16, 16)
fn look(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(next);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let p = (vec2<f32>(id.xy) + 0.5) * f32(Q) / vec2<f32>(size) - 0.5;
    // Swirl about the quadrant centre.
    let q = p - CQ;
    let w = max(1.0 - length(q) / SWIRL_RADIUS, 0.0);
    let ang = u.more.y * w * w;
    let cs = cos(ang);
    let sn = sin(ang);
    let sw = CQ + vec2(q.x * cs - q.y * sn, q.x * sn + q.y * cs);
    // Warp: sample at the warped radius, along the same ray.
    let r = length(p - C);
    var rs = r * (1.0 - u.warp.x) - u.warp.y * sin(TAU * r / RIPPLE_LENGTH - u.warp.z);
    let d = (r - u.warp.w) / BEAT_WAVE_WIDTH;
    if abs(d) < 1.0 {
        let b = 1.0 - d * d;
        rs -= u.more.x * b * b;
    }
    let k = select(1.0, rs / r, r > 0.0);
    let f = field(C + (sw - C) * k);
    let dens = max(f.x, 0.0);
    let h = u.hue.x + dens * f32(HUE_PER_DENSITY) + rs * u.hue.y + f.y * f32(HUE_PER_GROWTH);
    // Bright quickly, white-hot cores.
    let v = min(dens * 1.5, 255.0) * u.hue.z;
    let s = 255.0 - max(dens - 200.0, 0.0) * 2.0;
    var px = hsv(h, s, v);
    if u.spark.x > 0.0 {
        let c0 = vec2<i32>(round(p));
        var b = 0.0;
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                let c = c0 + vec2(dx, dy);
                let tw = twinkle(fold(c.x), fold(c.y));
                if tw > 0.0 {
                    b = max(b, tw * star(p - vec2<f32>(c)));
                }
            }
        }
        px = max(px, vec3(b * u.spark.x));
    }
    // Feedback: the last frame, sampled nearer the centre (so it streams
    // outward), faded, wherever it is brighter.
    let fz = C + (p - C) * u.more.z;
    let tr = textureSampleLevel(trail, mirror, uv(fz), 0.0).rgb * u.more.w;
    px = max(px, tr);
    textureStore(next, id.xy, vec4(px, 1.0));
}
