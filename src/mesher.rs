//! Chunk meshing. UV scheme and face layers are the same as GreedyMesherUtils (world-space tiling UVs + atlas tile/row),
//! but faces are emitted per block (culled) instead of greedy-merged: the visual result is identical.
use crate::chunk::{HEIGHT, VOLUME, WIDTH, DEPTH, index_of};

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub face: f32,
    pub uv: [f32; 2],
    pub tile: [f32; 2], // atlas column, atlas row (already includes the per-face layer)
}

pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// VoxelData.BlockUVs: tile column per block type (tile row = 0).
#[inline]
pub fn block_tile_x(b: u8) -> Option<f32> {
    if (1..=20).contains(&b) { Some((b - 1) as f32) } else { None }
}

fn face_layer(face: usize) -> i32 {
    match face {
        0 => 4,
        1 => 2,
        2 => 6,
        3 => 5,
        4 => 1,
        5 => 3,
        _ => 1,
    }
}

const NORMALS: [[i32; 3]; 6] = [[-1, 0, 0], [1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

fn u_coord(order_a: bool, v: usize) -> f32 {
    if order_a { if v == 0 || v == 1 { 0.0 } else { 1.0 } } else if v == 0 || v == 3 { 0.0 } else { 1.0 }
}
fn v_coord(order_a: bool, v: usize) -> f32 {
    if order_a { if v == 0 || v == 3 { 0.0 } else { 1.0 } } else if v == 0 || v == 1 { 0.0 } else { 1.0 }
}

/// (u axis, v axis, order_a)
fn basis(face: usize) -> ([f32; 3], [f32; 3], bool) {
    match face {
        0 => ([0., 0., 1.], [0., 1., 0.], true),
        1 => ([0., 0., 1.], [0., 1., 0.], false),
        2 => ([1., 0., 0.], [0., 0., 1.], false),
        3 => ([1., 0., 0.], [0., 0., 1.], true),
        4 => ([1., 0., 0.], [0., 1., 0.], true),
        5 => ([1., 0., 0.], [0., 1., 0.], false),
        _ => ([1., 0., 0.], [0., 1., 0.], true),
    }
}

fn base_uv(face: usize, order_a: bool, v: usize) -> [f32; 2] {
    let (mut u01, mut v01);
    if face == 2 || face == 3 {
        match v {
            0 => { u01 = 0.0; v01 = 0.0; }
            1 => { u01 = 0.0; v01 = 1.0; }
            2 => { u01 = 1.0; v01 = 1.0; }
            _ => { u01 = 1.0; v01 = 0.0; }
        }
    } else {
        let uc = u_coord(order_a, v);
        let vc = v_coord(order_a, v);
        match face {
            4 => { u01 = uc; v01 = vc; }
            5 => { u01 = 1.0 - uc; v01 = vc; }
            1 => { u01 = 1.0 - uc; v01 = vc; }
            _ => { u01 = uc; v01 = vc; }
        }
    }
    u01 = 1.0 - u01;
    if face == 2 {
        let old_u = u01;
        u01 = 1.0 - v01;
        v01 = old_u;
    }
    [u01, v01]
}

fn push_face(m: &mut MeshData, wx: i32, wy: i32, wz: i32, face: usize, tile_x: f32) {
    let (ua, va, order_a) = basis(face);
    // plane offset: +x/+y/+z faces sit on the far side of the block
    let mut origin = [wx as f32, wy as f32, wz as f32];
    match face {
        1 => origin[0] += 1.0,
        2 => origin[1] += 1.0,
        4 => origin[2] += 1.0,
        _ => {}
    }
    let u_origin = origin[0] * ua[0] + origin[1] * ua[1] + origin[2] * ua[2];
    let v_origin = origin[0] * va[0] + origin[1] * va[1] + origin[2] * va[2];
    let tile_row = (face_layer(face) - 1) as f32;
    let base = m.vertices.len() as u32;
    for v in 0..4 {
        let uc = u_coord(order_a, v);
        let vc = v_coord(order_a, v);
        let pos = [
            origin[0] + ua[0] * uc + va[0] * vc,
            origin[1] + ua[1] * uc + va[1] * vc,
            origin[2] + ua[2] * uc + va[2] * vc,
        ];
        let b = base_uv(face, order_a, v);
        m.vertices.push(Vertex {
            pos,
            face: face as f32,
            uv: [u_origin + b[0], v_origin + b[1]],
            tile: [tile_x, tile_row],
        });
    }
    m.indices.extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
}

/// `get(x, y, z)` returns the block type at world coordinates (0 for air / outside).
pub fn mesh_chunk<F: Fn(i32, i32, i32) -> u8>(types: &[u8], cx: i32, cz: i32, get: F) -> MeshData {
    debug_assert!(types.len() == VOLUME);
    let mut m = MeshData { vertices: Vec::new(), indices: Vec::new() };
    let bx = cx * WIDTH as i32;
    let bz = cz * DEPTH as i32;
    for z in 0..DEPTH {
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let b = types[index_of(x, y, z)];
                let tile_x = match block_tile_x(b) {
                    Some(t) => t,
                    None => continue,
                };
                let wx = bx + x as i32;
                let wy = y as i32;
                let wz = bz + z as i32;
                for face in 0..6 {
                    let n = NORMALS[face];
                    let (nx, ny, nz) = (wx + n[0], wy + n[1], wz + n[2]);
                    let nb = if ny < 0 || ny >= HEIGHT as i32 {
                        0
                    } else if nx >= bx && nx < bx + WIDTH as i32 && nz >= bz && nz < bz + DEPTH as i32 {
                        types[index_of((nx - bx) as usize, ny as usize, (nz - bz) as usize)]
                    } else {
                        get(nx, ny, nz)
                    };
                    if block_tile_x(nb).is_some() {
                        continue;
                    }
                    push_face(&mut m, wx, wy, wz, face, tile_x);
                }
            }
        }
    }
    m
}
