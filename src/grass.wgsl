// GPU grass billboards, matching GrassCompiledShad ("Shader Graphs/GrassShad") and the GrassGPUManager quad:
//  - vertex: billboard around the instance origin (the same rule as TreeShad / DefBillboardShad, see tree.wgsl)
//  - fragment: sprite sampled from the atlas with 1/16 texel snapping (_Resolution = 16), point filter, mirror
//    addressing, a wind offset from simple noise over world XY, dither alpha test (threshold 0.5), fog.
//  - the "near the selected block" dither of the original is not in the port yet (no block highlight), so it is skipped.
// Bind group: the same layout as the tree pipeline (binding 0 globals, binding 1 the atlas texture).

struct Globals {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    fog: vec4<f32>,      // rgb = fog color, a = density
    sun_dir: vec4<f32>,
    misc: vec4<f32>,     // x = time (s), yz = viewport size in pixels, w = dither on (1 in game)
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var tex: texture_2d<f32>;

// Chunk appearance: terrain, trees and grass rise out of the mist when a chunk is fully generated.
// The birth time comes from the CPU (BIRTH_STEP in islands.rs is 0.05 s).
const APPEAR_SECONDS: f32 = 0.9;
const APPEAR_RISE: f32 = 12.0;
const APPEAR_HAZE: f32 = 0.92;

// 1 at birth, easing to 0 (cubic ease-out): how far the chunk still has to rise and how misty it still is
fn appear(birth: f32) -> f32 {
    let a = clamp((g.misc.x - birth) / APPEAR_SECONDS, 0.0, 1.0);
    let r = 1.0 - a;
    return r * r * r;
}

struct VIn {
    @location(0) v: vec3<f32>,      // quad corner, -0.5..0.5
    @location(1) uv: vec2<f32>,     // quad uv, 0..1 (v = 0 at the bottom)
    @location(2) o: vec3<f32>,      // instance origin
    @location(3) c0: vec3<f32>,     // basis of the object matrix (R * S)
    @location(4) c1: vec3<f32>,
    @location(5) c2: vec3<f32>,
    @location(6) rect: vec4<f32>,   // atlas rect: x, y (top row), w, h in pixels
    @location(7) birth: f32,        // time the chunk appeared
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
    @location(2) @interpolate(flat) rect: vec4<f32>,
    @location(3) haze: f32,
};

@vertex
fn vs_main(a: VIn) -> VOut {
    let vs = a.c0 * a.v.x + a.c1 * a.v.y + a.c2 * a.v.z;
    let dx = g.cam_pos.x - a.o.x;
    let dz = g.cam_pos.z - a.o.z;
    var th = atan2(dx, dz);
    if (dx * dx + dz * dz <= 1e-8) {
        th = 0.0;
    }
    let s = sin(th);
    let c = cos(th);
    let r = vec3<f32>(c * vs.x + s * vs.z, vs.y, c * vs.z - s * vs.x);
    var world = a.o + a.c0 * r.x + a.c1 * r.y + a.c2 * r.z;
    let e = appear(a.birth);
    world.y = world.y - e * APPEAR_RISE;
    var o: VOut;
    o.clip = g.view_proj * vec4<f32>(world, 1.0);
    o.uv = a.uv;
    o.world = world;
    o.rect = a.rect;
    o.haze = e;
    return o;
}

// Hash_Tchou_2_1 (render-pipelines.core Hashes.hlsl): integer corner in, value in [0, 1)
fn hash_tchou_uint(v0: vec2<u32>) -> u32 {
    var v = v0;
    v.y = v.y ^ 1103515245u;
    v.x = v.x + v.y;
    v.x = v.x * v.y;
    v.x = v.x ^ (v.x >> 5u);
    v.x = v.x * 0x27d4eb2du;
    return v.x;
}

fn hash_tchou(p: vec2<f32>) -> f32 {
    let v = vec2<u32>(vec2<i32>(round(p)));
    return f32(hash_tchou_uint(v) >> 8u) * (1.0 / 16777215.0);
}

fn value_noise(uv: vec2<f32>) -> f32 {
    let i = floor(uv);
    var f = fract(uv);
    f = f * f * (3.0 - 2.0 * f);
    let bottom = mix(hash_tchou(i), hash_tchou(i + vec2<f32>(1.0, 0.0)), f.x);
    let top = mix(hash_tchou(i + vec2<f32>(0.0, 1.0)), hash_tchou(i + vec2<f32>(1.0, 1.0)), f.x);
    return mix(bottom, top, f.y);
}

// Simple Noise (deterministic), 3 octaves with weights 1/8, 1/4, 1/2
fn simple_noise(uv: vec2<f32>, scale: f32) -> f32 {
    return value_noise(uv * scale) * 0.125 + value_noise(uv * (scale * 0.5)) * 0.25 + value_noise(uv * (scale * 0.25)) * 0.5;
}

// Mirror addressing (SamplerState_Point_Mirror)
fn mirror1(x: f32) -> f32 {
    let m = x - 2.0 * floor(x * 0.5);
    return select(m, 2.0 - m, m > 1.0);
}

fn fog(col: vec3<f32>, world: vec3<f32>) -> vec4<f32> {
    let d = distance(world, g.cam_pos.xyz);
    let fog_amt = 1.0 - exp(-(d * g.fog.a) * (d * g.fog.a));
    return vec4<f32>(mix(col, g.fog.rgb, clamp(fog_amt, 0.0, 1.0)), 1.0);
}

@fragment
fn fs_grass(i: VOut) -> @location(0) vec4<f32> {
    let res = 16.0;
    // wind: the offset is quantised in time and in world XY, and grows towards the top of the quad
    let tq = round(g.misc.x * res) / res;
    let m = tq * 0.5;
    let wq = round(i.world.xy * res) / res;
    let wind_uv = wq + vec2<f32>(m + 0.0625, m);
    let wind = (i.uv.y + 0.5) * (0.1 * mix(simple_noise(wind_uv, 10.0), simple_noise(wind_uv, 2.0), 0.5));
    let quv = round(i.uv * res) / res;
    let su = mirror1(quv.x + wind);
    let sv = mirror1(quv.y + wind);
    let w = i32(i.rect.z);
    let h = i32(i.rect.w);
    let px = clamp(i32(floor(su * i.rect.z)), 0, w - 1);
    let py = clamp(i32(floor((1.0 - sv) * i.rect.w)), 0, h - 1);
    let texel = textureLoad(tex, vec2<i32>(i32(i.rect.x) + px, i32(i.rect.y) + py), 0);
    // alpha clip at 0.5. The original lerps towards a dithered alpha near the selected block (no selection here,
    // so the blend factor is 0 and the sprite alpha is used as is).
    if (texel.a < 0.5) {
        discard;
    }
    let c = fog(texel.rgb, i.world);
    return vec4<f32>(mix(c.rgb, g.fog.rgb, i.haze * APPEAR_HAZE), 1.0);
}
