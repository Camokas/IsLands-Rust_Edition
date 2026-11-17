//! Block break particles (`BlockDestroyPS` and `BlockDamagePS` prefabs with the `DestroyPSShad` shader graph).
//!
//! Each prefab is one burst at the block centre: 30 square particles from a box shape (the whole block volume),
//! launched in random directions, pulled down by gravity and bouncing off the solid blocks (collision module,
//! bounce 0.2, no dampening). Every particle is the item's icon cell of the items atlas, shrinks linearly to nothing
//! over its lifetime (size curve 1 -> 0) and is removed when the lifetime ends.
//!
//! The destroy burst lasts 2 s at speed 2 and size 0.1; the damage burst lasts 0.5 s at speed 0.25 (same size).
use crate::blocks;
use crate::store::World;

/// `Physics.gravity.y` of the project (`DynamicsManager`).
pub const GRAVITY: f32 = 9.81;
/// Collision radius of a particle: size 0.1, `radiusScale` 1, half of the size.
pub const PARTICLE_RADIUS: f32 = 0.05;
/// Bounce of the collision module (`m_Bounce` constant 0.2).
pub const BOUNCE: f32 = 0.2;

/// The numbers of one burst (both prefabs share the 30 particles and the 0.1 size).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// Particles in the burst (`m_Bursts` count 30).
    pub count: u32,
    /// Start speed (`startSpeed` constant).
    pub speed: f32,
    /// Start lifetime in seconds (`startLifetime` constant).
    pub life: f32,
    /// Start size in world units (`startSize` 0.1 times `startSizeY`/`startSizeZ` 1).
    pub size: f32,
}

/// `BlockDestroyPS`: the break burst.
pub const DESTROY: Style = Style { count: 30, speed: 2.0, life: 2.0, size: 0.1 };
/// `BlockDamagePS`: the puff of every hit that does not break the block yet.
pub const DAMAGE: Style = Style { count: 30, speed: 0.25, life: 0.5, size: 0.1 };
/// Hard cap of the prefab (`maxNumParticles` 1000).
pub const MAX_PARTICLES: usize = 1000;

/// One particle: `cell` is the item's icon cell (`AtlasPos`) on the items atlas (16 px cells, rows from the bottom).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub age: f32,
    pub life: f32,
    pub size: f32,
    pub cell: (i32, i32),
}

impl Particle {
    /// Size over lifetime: the curve goes from 1 to 0 linearly.
    pub fn current_size(&self) -> f32 {
        self.size * (1.0 - self.age / self.life).clamp(0.0, 1.0)
    }

    /// Whether the particle is solid at `p` (its box of `PARTICLE_RADIUS` overlaps a solid block).
    fn collides(world: &World, p: [f32; 3]) -> bool {
        let r = PARTICLE_RADIUS;
        let x0 = (p[0] - r).floor() as i32;
        let x1 = (p[0] + r).floor() as i32;
        let y0 = (p[1] - r).floor() as i32;
        let y1 = (p[1] + r).floor() as i32;
        let z0 = (p[2] - r).floor() as i32;
        let z1 = (p[2] + r).floor() as i32;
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

    /// One step of `dt` seconds: gravity, then motion axis by axis with a bounce off the solid blocks.
    /// Pushes a particle that overlaps a solid block out through the nearest free face of that block (the
    /// burst of a block that is still there starts inside it). Returns false when no free side was found.
    fn depenetrate(&mut self, world: &World) -> bool {
        let r = PARTICLE_RADIUS;
        let cell = [self.pos[0].floor() as i32, self.pos[1].floor() as i32, self.pos[2].floor() as i32];
        // (axis, sign, target coordinate, neighbour block)
        let mut best: Option<(f32, usize, [f32; 3])> = None;
        for axis in 0..3 {
            for sign in [-1i32, 1] {
                let mut nb = cell;
                nb[axis] += sign;
                if blocks::is_solid(world.block(nb[0], nb[1], nb[2])) {
                    continue;
                }
                let mut target = self.pos;
                target[axis] = if sign > 0 { cell[axis] as f32 + 1.0 + r } else { cell[axis] as f32 - r };
                let cost = (target[axis] - self.pos[axis]).abs();
                if best.map_or(true, |(c, _, _)| cost < c) {
                    best = Some((cost, axis, target));
                }
            }
        }
        match best {
            Some((_, _, target)) => {
                self.pos = target;
                true
            }
            None => false,
        }
    }

    /// One step of `dt` seconds: gravity, then motion axis by axis with a bounce off the solid blocks.
    /// A particle that starts inside a solid block is first pushed out of it (depenetration), so it does not
    /// stay hidden inside the block.
    pub fn step(&mut self, world: &World, dt: f32) {
        self.age += dt;
        self.vel[1] -= GRAVITY * dt;
        let c = [self.pos[0].floor() as i32, self.pos[1].floor() as i32, self.pos[2].floor() as i32];
        if blocks::is_solid(world.block(c[0], c[1], c[2])) {
            self.depenetrate(world);
        }
        for axis in [0usize, 2, 1] {
            let delta = self.vel[axis] * dt;
            if delta == 0.0 {
                continue;
            }
            let mut p = self.pos;
            p[axis] += delta;
            if Self::collides(world, p) {
                self.vel[axis] = -self.vel[axis] * BOUNCE;
            } else {
                self.pos = p;
            }
        }
    }
}

/// A pseudo-random value in [0, 1) that advances `seed`.
fn next_unit(seed: &mut u64) -> f32 {
    *seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    (crate::drops::splitmix64(*seed) >> 40) as f32 / (1u64 << 24) as f32
}

/// Spawns one burst of `style` at `centre` (the block centre). Positions are uniform in the block volume and the
/// directions are uniform on the sphere (box shape, random direction amount 1).
pub fn spawn(out: &mut Vec<Particle>, style: Style, centre: [f32; 3], cell: (i32, i32), seed: &mut u64) {
    for _ in 0..style.count {
        if out.len() >= MAX_PARTICLES {
            break;
        }
        let pos = [
            centre[0] + next_unit(seed) - 0.5,
            centre[1] + next_unit(seed) - 0.5,
            centre[2] + next_unit(seed) - 0.5,
        ];
        let z = 2.0 * next_unit(seed) - 1.0;
        let phi = std::f32::consts::TAU * next_unit(seed);
        let s = (1.0 - z * z).max(0.0).sqrt();
        let dir = [s * phi.cos(), z, s * phi.sin()];
        out.push(Particle {
            pos,
            vel: [dir[0] * style.speed, dir[1] * style.speed, dir[2] * style.speed],
            age: 0.0,
            life: style.life,
            size: style.size,
            cell,
        });
    }
}

/// Steps every particle and removes the ones whose lifetime has ended.
pub fn step_all(list: &mut Vec<Particle>, world: &World, dt: f32) {
    for p in list.iter_mut() {
        p.step(world, dt);
    }
    list.retain(|p| p.age < p.life);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_destroy_burst_is_thirty_particles_of_the_given_cell() {
        let mut out = Vec::new();
        let mut seed = 7u64;
        spawn(&mut out, DESTROY, [0.5, 0.5, 0.5], (3, 4), &mut seed);
        assert_eq!(out.len(), 30);
        assert!(out.iter().all(|p| p.cell == (3, 4) && p.life == 2.0 && p.size == 0.1));
        // every particle starts inside the block volume (box shape of one block)
        assert!(out.iter().all(|p| p.pos.iter().all(|c| (0.0..=1.0).contains(c))));
    }

    #[test]
    fn the_start_speed_is_the_style_speed() {
        let mut out = Vec::new();
        let mut seed = 99u64;
        spawn(&mut out, DAMAGE, [0.0, 0.0, 0.0], (0, 0), &mut seed);
        for p in &out {
            let v = (p.vel[0] * p.vel[0] + p.vel[1] * p.vel[1] + p.vel[2] * p.vel[2]).sqrt();
            assert!((v - DAMAGE.speed).abs() < 1e-4, "speed {v}");
        }
    }

    #[test]
    fn the_size_shrinks_linearly_to_nothing() {
        let p = Particle { pos: [0.0; 3], vel: [0.0; 3], age: 0.0, life: 2.0, size: 0.1, cell: (0, 0) };
        assert!((p.current_size() - 0.1).abs() < 1e-6);
        let half = Particle { age: 1.0, ..p };
        assert!((half.current_size() - 0.05).abs() < 1e-6);
        let end = Particle { age: 2.0, ..p };
        assert!(end.current_size().abs() < 1e-6);
    }

    #[test]
    fn a_particle_born_inside_a_solid_block_gets_out_of_it() {
        let db: crate::biomes::BiomeDatabase = serde_json::from_str(include_str!("../data/biomes.json")).unwrap();
        let mg: crate::mapgen::MapGenConfig = serde_json::from_str(include_str!("../data/mapgen.json")).unwrap();
        let wg: crate::world::WorldGenConfig = serde_json::from_str(include_str!("../data/worldgen.json")).unwrap();
        let world = World::new(1907535860, &db, &mg, &wg);
        let y = world.surface_y(8, 8).expect("island at the centre");
        assert!(blocks::is_solid(world.block(8, y, 8)));
        // the centre of the top block, moving up: it leaves the block and is not held inside
        let mut p = Particle { pos: [8.5, y as f32 + 0.5, 8.5], vel: [0.0, 2.0, 0.0], age: 0.0, life: 2.0, size: 0.1, cell: (0, 0) };
        for _ in 0..30 {
            p.step(&world, 0.02);
        }
        assert!(p.pos[1] > y as f32 + 1.0, "the particle leaves the block: y {}", p.pos[1]);
        // a particle born at rest inside the block is pushed out at once, and then it is never inside a block
        let mut q = Particle { pos: [8.5, y as f32 + 0.5, 8.5], vel: [0.0, 0.0, 0.0], age: 0.0, life: 2.0, size: 0.1, cell: (0, 0) };
        q.step(&world, 0.02);
        let c = [q.pos[0].floor() as i32, q.pos[1].floor() as i32, q.pos[2].floor() as i32];
        assert!(!blocks::is_solid(world.block(c[0], c[1], c[2])), "pushed out of the block: {:?}", q.pos);
        for _ in 0..200 {
            q.step(&world, 0.02);
            let c = [q.pos[0].floor() as i32, q.pos[1].floor() as i32, q.pos[2].floor() as i32];
            assert!(!blocks::is_solid(world.block(c[0], c[1], c[2])), "never inside a block: {:?}", q.pos);
        }
    }

    #[test]
    fn a_particle_falls_under_gravity_and_its_lifetime_removes_it() {
        let db: crate::biomes::BiomeDatabase = serde_json::from_str(include_str!("../data/biomes.json")).unwrap();
        let mg: crate::mapgen::MapGenConfig = serde_json::from_str(include_str!("../data/mapgen.json")).unwrap();
        let wg: crate::world::WorldGenConfig = serde_json::from_str(include_str!("../data/worldgen.json")).unwrap();
        let world = World::new(1907535860, &db, &mg, &wg);
        let mut list = Vec::new();
        list.push(Particle { pos: [0.5, 100.0, 0.5], vel: [0.0; 3], age: 0.0, life: 0.5, size: 0.1, cell: (0, 0) });
        step_all(&mut list, &world, 0.1);
        assert!(list[0].vel[1] < -0.9 && list[0].vel[1] > -1.0, "vel {}", list[0].vel[1]);
        assert!(list[0].pos[1] < 100.0);
        step_all(&mut list, &world, 0.5);
        assert!(list.is_empty(), "removed after its lifetime");
    }
}
