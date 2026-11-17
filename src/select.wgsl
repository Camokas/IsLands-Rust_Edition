// Block selection (BlockSelectionShad): the selection texture on the faces of the selected block's cube.
// The face UV covers the whole texture once, so the four corner brackets of the texture sit on the corners of
// each face; the texture's alpha cuts out everything else. Unlit, no fog (the Unlit target).

struct Globals {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    fog: vec4<f32>,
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
};

@vertex
fn vs_main(v: VIn) -> VOut {
    var o: VOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    return o;
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(tex));
    let t = clamp(vec2<i32>(floor(i.uv * vec2<f32>(dims))), vec2<i32>(0, 0), dims - vec2<i32>(1, 1));
    let c = textureLoad(tex, t, 0);
    if (c.a < 0.5) {
        discard;
    }
    // the texture's alpha cuts the brackets; their colour is white (the texture's own RGB is black)
    return vec4<f32>(1.0, 1.0, 1.0, 1.0);
}
