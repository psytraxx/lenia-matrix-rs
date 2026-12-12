// Lenia on an N×N torus on the GPU (N, LOG_N and WG are prepended by
// field.rs). One workgroup transforms one line of N complex values in
// workgroup memory: forward FFTs are decimation in time (bit-reversed in,
// natural out), inverse ones decimation in frequency (natural in,
// bit-reversed out), so no reordering pass is needed.
//
// Each step: rows_fwd (rows of A, written transposed), cols_conv (each
// column forward, times the kernel spectrum, inverse), rows_inv (rows
// inverse, then growth and the update of the top-left quadrant, mirrored
// into the other three, and the snapshot the renderer reads).

struct Uniforms {
    // Kernel radius in cells, growth centre and width, Lenia time per step.
    rule: vec4<f32>,
    beta: vec4<f32>,
    // Stamp: top-left cell, orientation; and the kernel's ring count.
    stamp: vec4<u32>,
    // Stamp: footprint (oriented) and source size, in cells.
    stamp_size: vec4<u32>,
    // Stamp: cells per source cell; fade factor.
    scale: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read_write> a: array<f32>;
@group(0) @binding(2) var<storage, read_write> spec: array<vec2<f32>>;
@group(0) @binding(3) var<storage, read_write> khat: array<f32>;
@group(0) @binding(4) var<storage, read> twiddle: array<vec2<f32>>;
@group(0) @binding(5) var<storage, read> cells: array<f32>;
@group(0) @binding(6) var<storage, read_write> blocks: array<f32>;
@group(0) @binding(7) var snapshot: texture_storage_2d<rgba16float, write>;

var<workgroup> line: array<vec2<f32>, N>;
var<workgroup> partial: array<f32, WG>;

fn cmul(x: vec2<f32>, y: vec2<f32>) -> vec2<f32> {
    return vec2(x.x * y.x - x.y * y.y, x.x * y.y + x.y * y.x);
}

fn rev(i: u32) -> u32 {
    return reverseBits(i) >> (32u - LOG_N);
}

// exp(∓2πi·j/(2m)) for the stage with half-size m = 2^s.
fn tw(j: u32, s: u32, inverse: bool) -> vec2<f32> {
    let w = twiddle[j << (LOG_N - 1u - s)];
    return select(w, vec2(w.x, -w.y), inverse);
}

// Decimation in time: `line` bit-reversed in, natural out.
fn fft_dit(t: u32, inverse: bool) {
    for (var s = 0u; s < LOG_N; s++) {
        workgroupBarrier();
        let m = 1u << s;
        for (var b = t; b < N / 2u; b += WG) {
            let j = b & (m - 1u);
            let i0 = ((b >> s) << (s + 1u)) | j;
            let v = cmul(tw(j, s, inverse), line[i0 + m]);
            let x = line[i0];
            line[i0] = x + v;
            line[i0 + m] = x - v;
        }
    }
    workgroupBarrier();
}

// Decimation in frequency: `line` natural in, bit-reversed out.
fn fft_dif(t: u32, inverse: bool) {
    for (var k = 0u; k < LOG_N; k++) {
        workgroupBarrier();
        let s = LOG_N - 1u - k;
        let m = 1u << s;
        for (var b = t; b < N / 2u; b += WG) {
            let j = b & (m - 1u);
            let i0 = ((b >> s) << (s + 1u)) | j;
            let x = line[i0];
            let y = line[i0 + m];
            line[i0] = x + y;
            line[i0 + m] = cmul(x - y, tw(j, s, inverse));
        }
    }
    workgroupBarrier();
}

fn bump(r: f32) -> f32 {
    if r <= 0.0 || r >= 1.0 {
        return 0.0;
    }
    return exp(4.0 - 1.0 / (r * (1.0 - r)));
}

// lenia::kernel: rings of bumps, at distance d in units of the radius.
fn kernel(d: f32) -> f32 {
    if d >= 1.0 {
        return 0.0;
    }
    let br = d * f32(u.stamp.w);
    let i = floor(br);
    return u.beta[u32(i)] * bump(br - i);
}

fn signed(i: u32) -> f32 {
    return select(f32(i), f32(i) - f32(N), i >= N / 2u);
}

// Rows of the kernel (centred on cell 0), forward, written transposed.
@compute @workgroup_size(WG)
fn kernel_rows(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    let y = wg.x;
    let dy = signed(y);
    for (var x = t; x < N; x += WG) {
        let dx = signed(x);
        line[rev(x)] = vec2(kernel(sqrt(dx * dx + dy * dy) / u.rule.x), 0.0);
    }
    fft_dit(t, false);
    for (var k = t; k < N; k += WG) {
        spec[k * N + y] = line[k];
    }
}

// Columns forward (the kernel's).
@compute @workgroup_size(WG)
fn cols_fwd(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    let k = wg.x;
    for (var y = t; y < N; y += WG) {
        line[rev(y)] = spec[k * N + y];
    }
    fft_dit(t, false);
    for (var y = t; y < N; y += WG) {
        spec[k * N + y] = line[y];
    }
}

// The kernel spectrum, normalised (the DC term is the kernel's sum) and
// including the inverse transform's 1/N². Real: the kernel is even.
@compute @workgroup_size(WG)
fn kernel_store(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.y * N + id.x;
    khat[i] = spec[i].x / (spec[0].x * f32(N) * f32(N));
}

// Rows of A forward, written transposed.
@compute @workgroup_size(WG)
fn rows_fwd(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    let y = wg.x;
    for (var x = t; x < N; x += WG) {
        line[rev(x)] = vec2(a[y * N + x], 0.0);
    }
    fft_dit(t, false);
    for (var k = t; k < N; k += WG) {
        spec[k * N + y] = line[k];
    }
}

// Each column: forward, times the kernel spectrum, inverse.
@compute @workgroup_size(WG)
fn cols_conv(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    let k = wg.x;
    for (var y = t; y < N; y += WG) {
        line[rev(y)] = spec[k * N + y];
    }
    fft_dit(t, false);
    for (var y = t; y < N; y += WG) {
        line[y] *= khat[k * N + y];
    }
    fft_dif(t, true);
    for (var y = t; y < N; y += WG) {
        spec[k * N + y] = line[rev(y)];
    }
}

// Rows of the top-left half inverse: U = K ∗ A. Then G = growth(U), the
// update A += dt·G (clipped to 0..1) mirrored into all four quadrants, and
// the snapshot (A, G) of the top-left quadrant.
@compute @workgroup_size(WG)
fn rows_inv(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    let y = wg.x;
    for (var k = t; k < N; k += WG) {
        line[k] = spec[k * N + y];
    }
    fft_dif(t, true);
    let my = N - 1u - y;
    for (var x = t; x < N / 2u; x += WG) {
        let d = line[rev(x)].x - u.rule.y;
        let g = 2.0 * exp(-d * d / (2.0 * u.rule.z * u.rule.z)) - 1.0;
        let v = clamp(a[y * N + x] + u.rule.w * g, 0.0, 1.0);
        let mx = N - 1u - x;
        a[y * N + x] = v;
        a[y * N + mx] = v;
        a[my * N + x] = v;
        a[my * N + mx] = v;
        textureStore(snapshot, vec2(x, y), vec4(v, g, 0.0, 0.0));
    }
}

// Mean density of each panel cell of the top-left quadrant (one workgroup
// each).
@compute @workgroup_size(WG)
fn coarse(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    let c = N / 64u;
    var sum = 0.0;
    for (var i = t; i < c * c; i += WG) {
        sum += a[(wg.y * c + i / c) * N + wg.x * c + i % c];
    }
    partial[t] = sum;
    for (var s = WG / 2u; s > 0u; s >>= 1u) {
        workgroupBarrier();
        if t < s {
            partial[t] += partial[t + s];
        }
    }
    if t == 0u {
        blocks[wg.y * 32u + wg.x] = partial[0] / f32(c * c);
    }
}

@compute @workgroup_size(16, 16)
fn fade(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.y * N + id.x;
    a[i] *= u.scale.y;
}

// The top-left quadrant onto the other three, mirrored.
@compute @workgroup_size(16, 16)
fn symmetrize(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = id.x;
    let y = id.y;
    if x >= N / 2u || y >= N / 2u {
        return;
    }
    let v = a[y * N + x];
    let mx = N - 1u - x;
    let my = N - 1u - y;
    a[y * N + mx] = v;
    a[my * N + x] = v;
    a[my * N + mx] = v;
}

fn source(x: i32, y: i32) -> f32 {
    let w = i32(u.stamp_size.z);
    let h = i32(u.stamp_size.w);
    if x < 0 || y < 0 || x >= w || y >= h {
        return 0.0;
    }
    return cells[y * w + x];
}

// One creature, scaled up (bilinear) and oriented, added at `stamp.xy`.
@compute @workgroup_size(16, 16)
fn stamp(@builtin(global_invocation_id) id: vec3<u32>) {
    let pw = u.stamp_size.x;
    let ph = u.stamp_size.y;
    if id.x >= pw || id.y >= ph {
        return;
    }
    let o = u.stamp.z;
    // Undo the flips, then the transpose.
    let qx = select(id.x, pw - 1u - id.x, (o & 2u) != 0u);
    let qy = select(id.y, ph - 1u - id.y, (o & 4u) != 0u);
    let p = select(vec2(qx, qy), vec2(qy, qx), (o & 1u) != 0u);
    let f = (vec2<f32>(p) + 0.5) / u.scale.x - 0.5;
    let f0 = floor(f);
    let tt = f - f0;
    let x0 = i32(f0.x);
    let y0 = i32(f0.y);
    let top = mix(source(x0, y0), source(x0 + 1, y0), tt.x);
    let bottom = mix(source(x0, y0 + 1), source(x0 + 1, y0 + 1), tt.x);
    let v = mix(top, bottom, tt.y);
    let i = ((u.stamp.y + id.y) % N) * N + (u.stamp.x + id.x) % N;
    a[i] = min(a[i] + v, 1.0);
}
