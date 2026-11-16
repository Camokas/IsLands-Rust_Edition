struct Globals {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    fog: vec4<f32>,      // rgb = fog color, a = density
    sun_dir: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var tex: texture_2d<f32>;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
};

@vertex
fn vs_main(v: VIn) -> VOut {
    var o: VOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    o.world = v.pos;
    return o;
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(tex));
    let px = clamp(vec2<i32>(i.uv * dims), vec2<i32>(0, 0), vec2<i32>(dims) - vec2<i32>(1, 1));
    let t = textureLoad(tex, px, 0);
    if (t.a < 0.5) { discard; }
    var col = t.rgb;
    let d = distance(i.world, g.cam_pos.xyz);
    let fog_amt = 1.0 - exp(-(d * g.fog.a) * (d * g.fog.a));
    col = mix(col, g.fog.rgb, clamp(fog_amt, 0.0, 1.0));
    return vec4<f32>(col, 1.0);
}