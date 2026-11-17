//! Items lying in the world (`WorldDropManager` drops of the single player game).
//!
//! A drop is spawned at the broken block's centre with an upward launch, falls under gravity, collides with the
//! solid blocks, waits `DROP_START_COOLDOWN` before it can be picked up and is taken by the player when the
//! player is within `DROP_PICKUP_TRIGGER_RADIUS_WORLD`. Drops live `DROP_PREFAB_LIFETIME` seconds and vanish
//! below `DROP_KILL_Y`.
//!
//! The drop is shown with the block it came from (Unity shows the item model): see `islands` for the mesh.
use crate::blocks;
use crate::drops::{DROP_KILL_Y, DROP_PICKUP_TRIGGER_RADIUS_WORLD, DROP_PREFAB_LIFETIME, DROP_START_COOLDOWN, GRAVITY_Y};
use crate::store::World;

/// Half size of a drop (its prefab is scaled by `DROP_SCALE` 0.25 on a unit cube).
pub const DROP_HALF: f32 = 0.125;
/// Upward launch speed of a spawned drop (`SP_SPAWN_LAUNCH_FORCE` range 3.25..4, middle value).
pub const LAUNCH_SPEED: f32 = 3.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldDrop {
    pub item: i32,
    pub count: i32,
    /// Block shown for the drop.
    pub block: u8,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub grounded: bool,
    pub age: f32,
    pub cooldown: f32,
    /// `_StartLifeTime`: the game time the drop appeared (its icon glows from it, see `drop_glow`)
    pub born: f32,
}

impl WorldDrop {
    pub fn spawn(item: i32, count: i32, block: u8, origin: [f32; 3]) -> Self {
        Self { item, count, block, pos: origin, vel: [0.0, LAUNCH_SPEED, 0.0], grounded: false, age: 0.0, cooldown: DROP_START_COOLDOWN, born: 0.0 }
    }

    fn collides(world: &World, p: [f32; 3]) -> bool {
        let x0 = (p[0] - DROP_HALF).floor() as i32;
        let x1 = (p[0] + DROP_HALF).floor() as i32;
        let y0 = (p[1] - DROP_HALF).floor() as i32;
        let y1 = (p[1] + DROP_HALF).floor() as i32;
        let z0 = (p[2] - DROP_HALF).floor() as i32;
        let z1 = (p[2] + DROP_HALF).floor() as i32;
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    if blocks::is_solid(world.block(x, y, z)) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// One physics step of `dt` seconds (axis by axis, like the player).
    pub fn step(&mut self, world: &World, dt: f32) {
        self.age += dt;
        self.cooldown = (self.cooldown - dt).max(0.0);
        self.vel[1] = (self.vel[1] + GRAVITY_Y * dt).max(-60.0);
        self.grounded = false;
        for axis in [0usize, 2, 1] {
            let delta = self.vel[axis] * dt;
            if delta == 0.0 {
                continue;
            }
            let mut p = self.pos;
            p[axis] += delta;
            if !Self::collides(world, p) {
                self.pos = p;
            } else {
                if axis == 1 && delta < 0.0 {
                    self.grounded = true;
                }
                self.vel[axis] = 0.0;
            }
        }
    }

    pub fn expired(&self) -> bool {
        self.age >= DROP_PREFAB_LIFETIME || self.pos[1] < DROP_KILL_Y
    }

    /// Whether the player at `feet` can take this drop now.
    pub fn in_pickup_range(&self, feet: [f32; 3]) -> bool {
        if self.cooldown > 0.0 {
            return false;
        }
        let c = [feet[0], feet[1] + 1.0, feet[2]];
        let (dx, dy, dz) = (self.pos[0] - c[0], self.pos[1] - c[1], self.pos[2] - c[2]);
        (dx * dx + dy * dy + dz * dz).sqrt() <= DROP_PICKUP_TRIGGER_RADIUS_WORLD
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_starts_with_a_cooldown_and_an_upward_launch() {
        let d = WorldDrop::spawn(1, 2, 3, [0.5, 10.0, 0.5]);
        assert!(d.cooldown > 0.0);
        assert!(d.vel[1] > 0.0);
        assert!(!d.in_pickup_range([0.5, 9.0, 0.5]));
    }
}

/// The glow added to a drop's icon (`DropShad`): `clamp(sin(2 * (StartLifeTime + Time)), 0, 0.5)` times the glow colour
/// (white), where `born` is `StartLifeTime` and `time` is the game time.
pub fn drop_glow(born: f32, time: f32) -> f32 {
    (2.0 * (born + time)).sin().clamp(0.0, 0.5)
}

#[cfg(test)]
mod glow_tests {
    use super::drop_glow;

    #[test]
    fn the_glow_pulses_between_zero_and_half_from_the_birth_time() {
        // sin(2 * t): 0.5 at the top (clamped), 0 below zero
        assert!((drop_glow(0.0, std::f32::consts::FRAC_PI_4) - 0.5).abs() < 1e-6);
        assert!(drop_glow(0.0, -std::f32::consts::FRAC_PI_4).abs() < 1e-6);
        assert!((drop_glow(1.0, 0.0) - (2.0f32).sin().clamp(0.0, 0.5)).abs() < 1e-6, "the birth time adds to the time");
    }
}
