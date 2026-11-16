//! Player physics: axis-aligned box (capsule 0.4 radius / 2.0 height of the Unity prefab) vs voxel world.
use crate::blocks::is_solid;
use crate::store::World;

pub const HALF_W: f32 = 0.4;
pub const HEIGHT: f32 = 2.0;
pub const MOVE_SPEED: f32 = 3.5;
pub const JUMP_VELOCITY: f32 = 5.0;
pub const GRAVITY: f32 = -9.81;
pub const FIXED_DT: f32 = 0.02; // Time.fixedDeltaTime of the Unity project (0.01999999)

pub struct Player {
    pub pos: [f32; 3], // feet
    pub vel: [f32; 3],
    pub grounded: bool,
}

impl Player {
    pub fn new(pos: [f32; 3]) -> Self {
        Player { pos, vel: [0.0; 3], grounded: false }
    }

    fn collides(&self, world: &World, p: [f32; 3]) -> bool {
        let x0 = (p[0] - HALF_W).floor() as i32;
        let x1 = (p[0] + HALF_W).floor() as i32;
        let y0 = p[1].floor() as i32;
        let y1 = (p[1] + HEIGHT - 0.001).floor() as i32;
        let z0 = (p[2] - HALF_W).floor() as i32;
        let z1 = (p[2] + HALF_W).floor() as i32;
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    if is_solid(world.block(x, y, z)) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// One fixed physics step. `wish` is the desired horizontal velocity (already scaled by move speed).
    pub fn step(&mut self, world: &World, wish: [f32; 2], jump: bool) {
        let dt = FIXED_DT;
        // acceleration 100 (Unity prefab) -> practically immediate
        let max_dv = 100.0 * dt;
        for (i, w) in wish.iter().enumerate() {
            let axis = if i == 0 { 0 } else { 2 };
            let dv = w - self.vel[axis];
            self.vel[axis] += dv.clamp(-max_dv, max_dv);
        }
        if jump && self.grounded {
            self.vel[1] = JUMP_VELOCITY;
            self.grounded = false;
        }
        self.vel[1] += GRAVITY * dt;
        if self.vel[1] < -60.0 {
            self.vel[1] = -60.0;
        }

        // move axis by axis
        for axis in [0usize, 2, 1] {
            let delta = self.vel[axis] * dt;
            if delta == 0.0 {
                continue;
            }
            let mut p = self.pos;
            p[axis] += delta;
            if !self.collides(world, p) {
                self.pos = p;
                if axis == 1 {
                    self.grounded = false;
                }
            } else {
                if axis == 1 {
                    self.grounded = delta < 0.0;
                    // snap to the block boundary
                    if delta < 0.0 {
                        self.pos[1] = self.pos[1].floor();
                        if self.collides(world, self.pos) {
                            self.pos[1] += 1.0;
                        }
                    }
                }
                self.vel[axis] = 0.0;
            }
        }
    }
}
