struct Globals {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    fog: vec4<f32>,      // rgb = fog color (linear), a = density
    sun_dir: vec4<f32>,  // xyz = direction towards the sun, w = ambient
    misc: vec4<f32>,     // x = clock (s)
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;

// Chunk appearance: terrain, trees and grass fade in out of the mist when a chunk is fully generated.
// The birth time comes from the CPU (BIRTH_STEP in islands.rs is 0.05 s); cam_pos.w is 1 when the fade-in is on.
const APPEAR_SECONDS: f32 = 0.9;
const APPEAR_HAZE: f32 = 0.92;

// 1 at birth, easing to 0 (cubic ease-out): how misty the chunk still is
fn appear(birth: f32) -> f32 {
    if (g.cam_pos.w < 0.5) {
        return 0.0;
    }
    let a = clamp((g.misc.x - birth) / APPEAR_SECONDS, 0.0, 1.0);
    let r = 1.0 - a;
    return r * r * r;
}

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) face: f32,
    @location(2) uv: vec2<f32>,
    @location(3) tile: vec2<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // tile and face are per-quad integers: flat, so no interpolated value can truncate to a neighbouring tile
    @location(1) @interpolate(flat) tile: vec2<f32>,
    @location(2) @interpolate(flat) face: f32,
    @location(3) world: vec3<f32>,
    @location(4) haze: f32,
};

@vertex
fn vs_main(v: VIn) -> VOut {
    var o: VOut;
    // the face index carries the birth step above its three low bits: face + 8 * step
    let fi = i32(round(v.face));
    let e = appear(f32(fi >> 3u) * 0.05);
    let p = v.pos;
    o.clip = g.view_proj * vec4<f32>(p, 1.0);
    o.uv = v.uv;
    o.tile = v.tile;
    o.face = f32(fi & 7);
    o.world = p;
    o.haze = e;
    return o;
}

fn face_normal(f: i32) -> vec3<f32> {
    switch f {
        case 0: { return vec3<f32>(-1.0, 0.0, 0.0); }
        case 1: { return vec3<f32>(1.0, 0.0, 0.0); }
        case 2: { return vec3<f32>(0.0, 1.0, 0.0); }
        case 3: { return vec3<f32>(0.0, -1.0, 0.0); }
        case 4: { return vec3<f32>(0.0, 0.0, 1.0); }
        default: { return vec3<f32>(0.0, 0.0, -1.0); }
    }
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    let f = fract(i.uv);
    let px = min(i32(f.x * 16.0), 15);
    let py = min(i32(f.y * 16.0), 15);
    let tx = i32(round(i.tile.x)) * 16 + px;
    let ty_unity = i32(round(i.tile.y)) * 16 + py;
    let ty = 1023 - ty_unity; // Unity atlas rows count from the bottom
    let tex = textureLoad(atlas, vec2<i32>(tx, ty), 0);
    if (tex.a < 0.5) { discard; }

    let n = face_normal(i32(round(i.face)));
    let diffuse = max(dot(n, normalize(g.sun_dir.xyz)), 0.0);
    let light = g.sun_dir.w + (1.0 - g.sun_dir.w) * diffuse;
    var col = tex.rgb * light;

    let d = distance(i.world, g.cam_pos.xyz);
    let fog_amt = 1.0 - exp(-(d * g.fog.a) * (d * g.fog.a));
    col = mix(col, g.fog.rgb, clamp(fog_amt, 0.0, 1.0));
    col = mix(col, g.fog.rgb, i.haze * APPEAR_HAZE);
    return vec4<f32>(col, 1.0);
}
