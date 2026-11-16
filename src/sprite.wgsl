struct Globals {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    fog: vec4<f32>,
    sun_dir: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;

struct VIn {
    @location(0) pivot: vec3<f32>,
    @location(1) off: vec2<f32>,
    @location(2) texel: vec2<f32>, // unity pixel coords (origin bottom-left)
    @location(3) light: f32,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) texel: vec2<f32>,
    @location(1) world: vec3<f32>,
    @location(2) light: f32,
};

@vertex
fn vs_main(v: VIn) -> VOut {
    var o: VOut;
    let to = vec2<f32>(v.pivot.x - g.cam_pos.x, v.pivot.z - g.cam_pos.z);
    let f = normalize(to);
    let right = vec3<f32>(f.y, 0.0, -f.x);
    let world = v.pivot + right * v.off.x + vec3<f32>(0.0, v.off.y, 0.0);
    o.clip = g.view_proj * vec4<f32>(world, 1.0);
    o.texel = v.texel;
    o.world = world;
    o.light = v.light;
    return o;
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(atlas));
    let tx = clamp(i32(floor(i.texel.x)), 0, dims.x - 1);
    let ty = clamp(dims.y - 1 - i32(floor(i.texel.y)), 0, dims.y - 1);
    let tex = textureLoad(atlas, vec2<i32>(tx, ty), 0);
    if (tex.a < 0.5) { discard; }
    var col = tex.rgb * (g.sun_dir.w + (1.0 - g.sun_dir.w) * 0.8) * i.light;
    let d = distance(i.world, g.cam_pos.xyz);
    let fog_amt = 1.0 - exp(-(d * g.fog.a) * (d * g.fog.a));
    col = mix(col, g.fog.rgb, clamp(fog_amt, 0.0, 1.0));
    return vec4<f32>(col, 1.0);
}
