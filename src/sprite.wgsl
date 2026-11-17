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
    @location(4) glow: f32,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) texel: vec2<f32>,
    @location(1) world: vec3<f32>,
    @location(2) light: f32,
    @location(3) glow: f32,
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
    o.glow = v.glow;
    return o;
}

// Block break particles (DestroyPSShad): the original shows pale 2 x 2 tone squares (top lighter, bottom darker).
// They are marked by a negative texel.x = -1 - u (and texel.y = v over the quad); the colours are measured from the
// original's frames (sRGB bytes), not from the items atlas.
fn particle_color(u: f32, v: f32) -> vec3<f32> {
    var c = vec3<f32>(77.0, 115.0, 97.0);
    if (v >= 0.5) {
        if (u >= 0.5) { c = vec3<f32>(110.0, 143.0, 134.0); } else { c = vec3<f32>(119.0, 149.0, 143.0); }
    } else if (u >= 0.5) {
        c = vec3<f32>(71.0, 108.0, 90.0);
    }
    return pow(c / 255.0, vec3<f32>(2.2));
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    if (i.texel.x < 0.0) {
        return vec4<f32>(particle_color(-i.texel.x - 1.0, i.texel.y), 1.0);
    }
    let dims = vec2<i32>(textureDimensions(atlas));
    let tx = clamp(i32(floor(i.texel.x)), 0, dims.x - 1);
    let ty = clamp(dims.y - 1 - i32(floor(i.texel.y)), 0, dims.y - 1);
    let tex = textureLoad(atlas, vec2<i32>(tx, ty), 0);
    if (tex.a < 0.5) { discard; }
    // DropShad: BaseColor = texture * alpha + GlowColor * clamp(sin(2 * (StartLifeTime + Time)), 0, 0.5)
    var col = (tex.rgb + vec3<f32>(i.glow)) * (g.sun_dir.w + (1.0 - g.sun_dir.w) * 0.8) * i.light;
    let d = distance(i.world, g.cam_pos.xyz);
    let fog_amt = 1.0 - exp(-(d * g.fog.a) * (d * g.fog.a));
    col = mix(col, g.fog.rgb, clamp(fog_amt, 0.0, 1.0));
    return vec4<f32>(col, 1.0);
}
