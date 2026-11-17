// Trees, cacti and structures as billboards, matching the Unity shaders:
//  - vertex: TreeShad / DefBillboardShad "VertexDescription.Position" (see tree_visual.rs)
//  - tree fragment: TreeShad (texture alpha minus a screen-space sphere mask near the camera, Shader Graph
//    Dither threshold, base colour = texture + highlight, fog)
//  - structure fragment: DefBillboardShad (base colour = texture, alpha cut at 0.3)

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
    @location(0) v: vec3<f32>,
    @location(1) o: vec3<f32>,
    @location(2) c0: vec3<f32>,
    @location(3) c1: vec3<f32>,
    @location(4) c2: vec3<f32>,
    @location(5) uv: vec2<f32>,
    @location(6) birth: f32,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
    @location(2) haze: f32,
};

@vertex
fn vs_main(a: VIn) -> VOut {
    // vsub = L * v
    let vs = a.c0 * a.v.x + a.c1 * a.v.y + a.c2 * a.v.z;
    // theta from the camera direction (Arctangent2 of the normalized object->camera vector, Y axis)
    let dx = g.cam_pos.x - a.o.x;
    let dz = g.cam_pos.z - a.o.z;
    var th = atan2(dx, dz);
    if (dx * dx + dz * dz <= 1e-8) {
        th = 0.0;
    }
    let s = sin(th);
    let c = cos(th);
    // Rotate About Axis (0,1,0): out.x = c x + s z, out.z = c z - s x
    let r = vec3<f32>(c * vs.x + s * vs.z, vs.y, c * vs.z - s * vs.x);
    // object matrix applied once more: world = O + L * r
    var world = a.o + a.c0 * r.x + a.c1 * r.y + a.c2 * r.z;
    let e = appear(a.birth);
    world.y = world.y - e * APPEAR_RISE;
    var o: VOut;
    o.clip = g.view_proj * vec4<f32>(world, 1.0);
    o.uv = a.uv;
    o.world = world;
    o.haze = e;
    return o;
}

// Shader Graph Hash_Tchou_2_1 (integer-valued input)
fn hash_tchou(p: vec2<f32>) -> f32 {
    var v = vec2<u32>(vec2<i32>(round(p)));
    v.y = v.y ^ 1103515245u;
    v.x = v.x * v.y;
    v.x = v.x ^ (v.x >> 3u);
    v.x = v.x * 0x27d4eb2du;
    v.x = v.x ^ (v.x >> 15u);
    return f32(v.x) * (1.0 / 4294967295.0);
}

fn value_noise(uv: vec2<f32>) -> f32 {
    let i = floor(uv);
    var f = fract(uv);
    f = f * f * (3.0 - 2.0 * f);
    let bottom = mix(hash_tchou(i), hash_tchou(i + vec2<f32>(1.0, 0.0)), f.x);
    let top = mix(hash_tchou(i + vec2<f32>(0.0, 1.0)), hash_tchou(i + vec2<f32>(1.0, 1.0)), f.x);
    return mix(bottom, top, f.y);
}

// Shader Graph Simple Noise (deterministic), 3 octaves
fn simple_noise(uv: vec2<f32>, scale: f32) -> f32 {
    var o = value_noise(uv * (scale / 1.0)) * 0.125;
    o = o + value_noise(uv * (scale / 2.0)) * 0.25;
    o = o + value_noise(uv * (scale / 4.0)) * 0.5;
    return o;
}

// Shader Graph Dither: 4x4 ordered thresholds k/17, indexed by (x % 4) * 4 + (y % 4)
fn dither_threshold(x: u32, y: u32) -> f32 {
    var t = array<f32, 16>(1.0, 9.0, 3.0, 11.0, 13.0, 5.0, 15.0, 7.0, 4.0, 12.0, 2.0, 10.0, 16.0, 8.0, 14.0, 6.0);
    return t[(x % 4u) * 4u + (y % 4u)] / 17.0;
}

fn tex_texel(uv: vec2<f32>) -> vec4<f32> {
    let dims = vec2<f32>(textureDimensions(tex));
    let px = clamp(vec2<i32>(uv * dims), vec2<i32>(0, 0), vec2<i32>(dims) - vec2<i32>(1, 1));
    return textureLoad(tex, px, 0);
}

fn fog(col: vec3<f32>, world: vec3<f32>) -> vec4<f32> {
    let d = distance(world, g.cam_pos.xyz);
    let fog_amt = 1.0 - exp(-(d * g.fog.a) * (d * g.fog.a));
    return vec4<f32>(mix(col, g.fog.rgb, clamp(fog_amt, 0.0, 1.0)), 1.0);
}

@fragment
fn fs_tree(i: VOut) -> @location(0) vec4<f32> {
    let t = tex_texel(i.uv);
    // TreeShad: sphere mask around the camera in screen space, noise-animated
    let ndc = i.clip.xy / g.misc.yz;
    let tt = g.misc.x * 0.1;
    let n = simple_noise(vec2<f32>(tt, tt) + i.world.xy, 5.0);
    let coords = vec4<f32>(ndc.x + n, ndc.y + n, n, n);
    let dist4 = distance(coords, vec4<f32>(0.5));
    let radius = clamp(1.0 - distance(g.cam_pos.xz, i.world.xz) / 30.0, 0.0, 1.0);
    let mask = 1.0 - saturate((dist4 - radius) / (1.0 - 0.74));
    var alpha = t.a;
    if (g.misc.w > 0.5) {
        alpha = alpha - mask * 0.5;
    }
    // Alpha clip threshold: Dither(1, screen position) with DitherSize = 1
    let thr = 1.0 - dither_threshold(u32(floor(i.clip.x)), u32(floor(i.clip.y)));
    if (alpha - thr < 0.0) {
        discard;
    }
    let c = fog(t.rgb, i.world);
    return vec4<f32>(mix(c.rgb, g.fog.rgb, i.haze * APPEAR_HAZE), 1.0);
}

@fragment
fn fs_struct(i: VOut) -> @location(0) vec4<f32> {
    let t = tex_texel(i.uv);
    if (t.a - 0.3 < 0.0) {
        discard;
    }
    let c = fog(t.rgb, i.world);
    return vec4<f32>(mix(c.rgb, g.fog.rgb, i.haze * APPEAR_HAZE), 1.0);
}
