//! Frustum culling of chunks, trees and grass. Only skips draw calls: what is drawn does not change.
use crate::chunk::{DEPTH, HEIGHT, WIDTH};

/// Default far plane of the game camera (blocks); the Rust settings tab can change it.
pub const DEFAULT_FAR_PLANE: f32 = 1000.0;
/// Limits of the far plane setting. Past about 2000 the 32-bit depth buffer gets coarse and far terrain can flicker.
pub const FAR_PLANE_MIN: f32 = 64.0;
pub const FAR_PLANE_MAX: f32 = 4096.0;
/// Farthest the camera orbits from the player (blocks).
pub const MAX_ORBIT: f32 = 80.0;

/// Chunk radius beyond which nothing can reach the screen: the far plane plus the camera's distance from the player.
/// Chunks past it are never visible, so they are not generated however large the draw distance is.
pub fn visible_chunk_radius(far_plane: f32) -> i32 {
    ((far_plane + MAX_ORBIT) / WIDTH as f32).ceil() as i32 + 2
}

/// Side of a region in chunks (chunks are merged into one mesh per region).
pub const REGION: i32 = 4;

/// Planes (a, b, c, d) with a*x + b*y + c*z + d >= 0 inside, from a column-major view-projection matrix
/// (Gribb & Hartmann; depth in [0, 1] as Direct3D/wgpu uses).
pub fn frustum_planes(m: [[f32; 4]; 4]) -> [[f32; 4]; 6] {
    let row = |r: usize| [m[0][r], m[1][r], m[2][r], m[3][r]];
    let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
    let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
    let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
    [add(r3, r0), sub(r3, r0), add(r3, r1), sub(r3, r1), r2, sub(r3, r2)]
}

/// Whether the box [min, max] touches the frustum (conservative: a box is kept unless it is fully outside a plane).
pub fn aabb_visible(planes: &[[f32; 4]; 6], min: [f32; 3], max: [f32; 3]) -> bool {
    for p in planes {
        // the corner of the box furthest along the plane normal
        let x = if p[0] >= 0.0 { max[0] } else { min[0] };
        let y = if p[1] >= 0.0 { max[1] } else { min[1] };
        let z = if p[2] >= 0.0 { max[2] } else { min[2] };
        if p[0] * x + p[1] * y + p[2] * z + p[3] < 0.0 {
            return false;
        }
    }
    true
}

/// Box of chunk (cx, cz) grown by `margin` blocks on every side (trees and grass reach past their chunk).
pub fn chunk_aabb(cx: i32, cz: i32, margin: f32) -> ([f32; 3], [f32; 3]) {
    let x0 = (cx * WIDTH as i32) as f32;
    let z0 = (cz * DEPTH as i32) as f32;
    (
        [x0 - margin, -margin, z0 - margin],
        [x0 + WIDTH as f32 + margin, HEIGHT as f32 + margin, z0 + DEPTH as f32 + margin],
    )
}

/// Box of a region (REGION x REGION chunks starting at region (rx, rz)), grown by `margin` blocks.
pub fn region_aabb(rx: i32, rz: i32, margin: f32) -> ([f32; 3], [f32; 3]) {
    let span = REGION as f32;
    let x0 = rx as f32 * span * WIDTH as f32;
    let z0 = rz as f32 * span * DEPTH as f32;
    (
        [x0 - margin, -margin, z0 - margin],
        [x0 + span * WIDTH as f32 + margin, HEIGHT as f32 + margin, z0 + span * DEPTH as f32 + margin],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Perspective view-projection looking down -Z from the origin (wgpu-style depth), column-major.
    fn test_vp() -> [[f32; 4]; 4] {
        let f = 1.0 / (45.0f32.to_radians() / 2.0).tan();
        let (n, fa) = (0.5f32, 100.0f32);
        // view: identity (camera at origin looking down +Z in this simple test); proj maps z in [n, fa] to [0, 1]
        [
            [f, 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [0.0, 0.0, fa / (fa - n), 1.0],
            [0.0, 0.0, -n * fa / (fa - n), 0.0],
        ]
    }

    #[test]
    fn box_in_front_is_visible_and_box_behind_is_not() {
        let planes = frustum_planes(test_vp());
        let front = ([-1.0, -1.0, 10.0], [1.0, 1.0, 12.0]);
        let behind = ([-1.0, -1.0, -12.0], [1.0, 1.0, -10.0]);
        assert!(aabb_visible(&planes, front.0, front.1));
        assert!(!aabb_visible(&planes, behind.0, behind.1));
    }

    #[test]
    fn box_far_to_the_side_is_culled() {
        let planes = frustum_planes(test_vp());
        // 45 degree vertical FOV, 1:1 aspect: at z = 10 the half width is about 10
        assert!(!aabb_visible(&planes, [50.0, -1.0, 9.0], [52.0, 1.0, 11.0]));
    }

    #[test]
    fn nothing_beyond_the_visible_radius_can_be_on_screen() {
        // the nearest edge of the first chunk outside the radius is past the far plane even with the camera at full orbit
        for far in [DEFAULT_FAR_PLANE, FAR_PLANE_MIN, FAR_PLANE_MAX] {
            let r = visible_chunk_radius(far) as f32 * WIDTH as f32;
            assert!(r - MAX_ORBIT >= far, "far plane {far}");
        }
        assert!(visible_chunk_radius(DEFAULT_FAR_PLANE) < 128);
    }

    #[test]
    fn chunk_box_has_the_chunk_size_plus_margin() {
        let (min, max) = chunk_aabb(2, -1, 8.0);
        assert_eq!(min, [32.0 - 8.0, -8.0, -16.0 - 8.0]);
        assert_eq!(max, [48.0 + 8.0, 256.0 + 8.0, 0.0 + 8.0]);
    }
}
