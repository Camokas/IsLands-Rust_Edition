//! Player sprite Animator: the `Sprite.controller` of the Unity project, ported 1:1.
//!
//! - States, transitions, conditions, exit times, transition offsets and state speed come from
//!   data/player_controller.json (exported from the controller asset).
//! - Every state is a 1D simple blend tree on `Side`; the child clip gives the sprite of the current frame.
//!   Object-reference (sprite) curves are not interpolated: the child with the larger weight wins.
//! - Clip frames come from export/animations.json (see `Assets`).
//! - Parameters are driven like `PlayerSpriteManager` drives them (see `Facing`).
use crate::assets::{Assets, Clip};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[allow(dead_code)]
#[derive(Deserialize, Debug, Clone)]
pub struct Param {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
}

/// `AnimatorConditionMode`: 1 If, 2 IfNot, 3 Greater, 4 Less, 6 Equals, 7 NotEqual.
#[derive(Deserialize, Debug, Clone)]
pub struct Condition {
    pub mode: i32,
    pub param: String,
    pub threshold: f32,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Transition {
    pub dst: Option<String>,
    pub conditions: Vec<Condition>,
    pub has_exit_time: bool,
    pub exit_time: f32,
    pub offset: f32,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Child {
    pub threshold: f32,
    pub path: String,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Motion {
    pub param: String,
    pub children: Vec<Child>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct State {
    pub name: String,
    pub speed: f32,
    pub speed_param: Option<String>,
    pub motion: Option<Motion>,
    pub transitions: Vec<Transition>,
}

#[derive(Deserialize, Debug)]
pub struct Controller {
    pub parameters: Vec<Param>,
    pub default_state: String,
    pub states: Vec<State>,
}

/// The controller exported from `Sprite.controller` (parsed once).
pub fn controller() -> &'static Controller {
    static C: OnceLock<Controller> = OnceLock::new();
    C.get_or_init(|| serde_json::from_str(include_str!("../data/player_controller.json")).expect("player_controller.json"))
}

/// Animator state and parameters of the player character.
pub struct Animator {
    ctrl: &'static Controller,
    params: HashMap<String, f32>,
    state: usize,
    /// Seconds of clip time in the current state (state speed applied, entry offset included).
    clip_time: f32,
    /// Clips used by the blend trees, by asset path.
    clips: HashMap<String, Clip>,
}

impl Animator {
    pub fn new(assets: &Assets) -> Animator {
        let ctrl = controller();
        let mut clips = HashMap::new();
        for st in &ctrl.states {
            if let Some(m) = &st.motion {
                for c in &m.children {
                    if let Some(cl) = assets.clips.values().find(|k| k.path == c.path) {
                        clips.insert(c.path.clone(), cl.clone());
                    }
                }
            }
        }
        let params = ctrl.parameters.iter().map(|p| (p.name.clone(), 0.0)).collect();
        let state = ctrl.states.iter().position(|s| s.name == ctrl.default_state).unwrap_or(0);
        Animator { ctrl, params, state, clip_time: 0.0, clips }
    }

    /// Sets a float parameter, or a bool as 1.0 / 0.0.
    pub fn set(&mut self, name: &str, v: f32) {
        if let Some(p) = self.params.get_mut(name) {
            *p = v;
        }
    }

    pub fn get(&self, name: &str) -> f32 {
        self.params.get(name).copied().unwrap_or(0.0)
    }

    pub fn current_state(&self) -> &str {
        &self.ctrl.states[self.state].name
    }

    /// Blend weights of the children of `m` for the current `Side` value (1D simple blending).
    fn blend_weights(m: &Motion, side: f32) -> Vec<(usize, f32)> {
        let c = &m.children;
        if c.is_empty() {
            return Vec::new();
        }
        if side <= c[0].threshold {
            return vec![(0, 1.0)];
        }
        let last = c.len() - 1;
        if side >= c[last].threshold {
            return vec![(last, 1.0)];
        }
        for i in 0..last {
            let (t0, t1) = (c[i].threshold, c[i + 1].threshold);
            if side >= t0 && side <= t1 {
                let w1 = if t1 > t0 { (side - t0) / (t1 - t0) } else { 1.0 };
                return vec![(i, 1.0 - w1), (i + 1, w1)];
            }
        }
        vec![(last, 1.0)]
    }

    /// Child with the largest weight (sprite curves are not blended).
    fn dominant_child(m: &Motion, side: f32) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, w) in Self::blend_weights(m, side) {
            if best.map_or(true, |(_, bw)| w > bw) {
                best = Some((i, w));
            }
        }
        best.map(|(i, _)| i)
    }

    /// Length in seconds of the state's motion, weighted like the blend tree.
    fn state_length(&self, state: usize) -> f32 {
        let st = &self.ctrl.states[state];
        let Some(m) = &st.motion else { return 1.0 };
        let side = self.get(&m.param);
        let mut len = 0.0;
        for (i, w) in Self::blend_weights(m, side) {
            let l = self.clips.get(&m.children[i].path).map_or(1.0, |c| c.length);
            len += w * l;
        }
        len.max(1e-4)
    }

    fn state_speed(&self, state: usize) -> f32 {
        let st = &self.ctrl.states[state];
        match &st.speed_param {
            Some(p) => st.speed * self.get(p),
            None => st.speed,
        }
    }

    fn condition_met(&self, c: &Condition) -> bool {
        let v = self.get(&c.param);
        match c.mode {
            1 => v > 0.5,
            2 => v < 0.5,
            3 => v > c.threshold,
            4 => v < c.threshold,
            6 => (v - c.threshold).abs() < 1e-6,
            7 => (v - c.threshold).abs() >= 1e-6,
            _ => false,
        }
    }

    /// Advances the state machine by `dt` seconds (Animator update).
    pub fn update(&mut self, dt: f32) {
        self.clip_time += dt * self.state_speed(self.state);
        for _ in 0..4 {
            let st = &self.ctrl.states[self.state];
            let norm = self.clip_time / self.state_length(self.state);
            let fired = st.transitions.iter().find(|tr| {
                tr.conditions.iter().all(|c| self.condition_met(c)) && (!tr.has_exit_time || norm >= tr.exit_time)
            });
            let Some(tr) = fired else { break };
            let Some(dst) = tr.dst.as_ref().and_then(|d| self.ctrl.states.iter().position(|s| &s.name == d)) else { break };
            self.state = dst;
            self.clip_time = tr.offset * self.state_length(dst);
        }
    }

    /// Sprite name of the current frame, or None when the clip is missing.
    pub fn sprite(&self) -> Option<&str> {
        let st = &self.ctrl.states[self.state];
        let m = st.motion.as_ref()?;
        let child = &m.children[Self::dominant_child(m, self.get(&m.param))?];
        self.clips.get(&child.path)?.sprite_at(self.clip_time)
    }
}

/// Facing of the character as `PlayerSpriteManager` computes it from the world move direction:
/// the 8-way world side, the 5 visual views that drive `Side`, and the horizontal flip.
pub struct Facing {
    pub world_side: usize,
    pub visual: usize,
    pub flip_x: bool,
}

/// Unity view index order: 0 = (0,-1), 1 = (1,-1), 2 = (1,0), 3 = (1,1), 4 = (0,1), 5 = (-1,1), 6 = (-1,0), 7 = (-1,-1).
const SIDE_DIRS: [(i32, i32); 8] = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];

fn cam_forward(q: i32) -> (i32, i32) {
    match q & 3 {
        0 => (0, 1),
        1 => (1, 0),
        2 => (0, -1),
        _ => (-1, 0),
    }
}

/// Camera quadrant (0..3) for a camera yaw in radians: the Unity camera turns in 90 degree steps.
pub fn quadrant_from_yaw(yaw: f32) -> i32 {
    ((yaw / std::f32::consts::FRAC_PI_2).round() as i32).rem_euclid(4)
}

impl Facing {
    pub fn new() -> Facing {
        Facing { world_side: 4, visual: 4, flip_x: false }
    }

    /// `SetWorldMoveDir`: `w` is the horizontal world direction (x, z); `quadrant` the camera quadrant.
    pub fn update(&mut self, w: [f32; 2], quadrant: i32) {
        if w[0] * w[0] + w[1] * w[1] > 0.0001 {
            self.world_side = world_dir_to_side(w);
        }
        self.visual = world_side_to_visual(self.world_side, quadrant);
        // ApplyFlipVisualFromWorld: left of the camera flips, right does not, centre keeps the previous flip
        let lx = world_side_to_local_x(self.world_side, quadrant);
        if lx < 0 {
            self.flip_x = true;
        } else if lx > 0 {
            self.flip_x = false;
        }
    }
}

/// `WorldDirToSideIdx`: the direction is normalized and each component is snapped with a 0.35 dead zone.
fn world_dir_to_side(w: [f32; 2]) -> usize {
    let len = (w[0] * w[0] + w[1] * w[1]).sqrt();
    let (x, y) = (w[0] / len, w[1] / len);
    let sx = if x > 0.35 { 1 } else if x < -0.35 { -1 } else { 0 };
    let sy = if y > 0.35 { 1 } else if y < -0.35 { -1 } else { 0 };
    if (sx, sy) == (0, 0) {
        return 4;
    }
    SIDE_DIRS.iter().position(|&d| d == (sx, sy)).unwrap_or(4)
}

/// `WorldSideToVisualSide`: the world side seen from the camera, as one of the 5 views (0..4).
fn world_side_to_visual(world_side: usize, q: i32) -> usize {
    let w = SIDE_DIRS[world_side.min(7)];
    let f = cam_forward(q);
    let r = (f.1, -f.0);
    let lx = w.0 * r.0 + w.1 * r.1;
    let ly = w.0 * f.0 + w.1 * f.1;
    let mut sx = lx.signum();
    let sy = ly.signum();
    if sx < 0 {
        sx = 1;
    }
    let key = if (sx, sy) == (0, 0) { (0, 1) } else { (sx, sy) };
    match key {
        (0, -1) => 0,
        (1, -1) => 1,
        (1, 0) => 2,
        (1, 1) => 3,
        _ => 4,
    }
}

/// `WorldSideToLocalX`: sign of the world side along the camera right axis.
fn world_side_to_local_x(world_side: usize, q: i32) -> i32 {
    let w = SIDE_DIRS[world_side.min(7)];
    let f = cam_forward(q);
    let r = (f.1, -f.0);
    (w.0 * r.0 + w.1 * r.1).signum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anim() -> Animator {
        let ctrl = controller();
        Animator {
            ctrl,
            params: ctrl.parameters.iter().map(|p| (p.name.clone(), 0.0)).collect(),
            state: ctrl.states.iter().position(|s| s.name == ctrl.default_state).unwrap(),
            clip_time: 0.0,
            clips: HashMap::new(),
        }
    }

    #[test]
    fn controller_parses_with_ten_states() {
        let c = controller();
        assert_eq!(c.states.len(), 10);
        assert_eq!(c.default_state, "Idle");
        assert!(c.states.iter().all(|s| s.motion.is_some()));
    }

    #[test]
    fn walk_and_back_to_idle() {
        let mut a = anim();
        a.set("isWalk", 1.0);
        a.update(0.0);
        assert_eq!(a.current_state(), "Walk");
        a.set("isWalk", 0.0);
        a.update(0.0);
        assert_eq!(a.current_state(), "Idle");
    }

    #[test]
    fn jump_pulse_then_fall_and_land() {
        let mut a = anim();
        a.set("isJump", 1.0);
        a.update(0.0);
        assert_eq!(a.current_state(), "StartJump");
        a.set("isJump", 0.0);
        a.set("isFall", 1.0);
        // StartJump -> Fall after its exit time (1.0 normalized, clip missing here so length 1 s)
        a.update(1.1);
        assert_eq!(a.current_state(), "Fall");
        a.set("isFall", 1.0);
        a.update(0.0);
        assert_eq!(a.current_state(), "Fall");
        a.set("isFall", 0.0);
        a.update(0.0);
        assert_eq!(a.current_state(), "EndJump");
    }

    #[test]
    fn world_side_maps_like_unity() {
        // moving towards the camera-forward direction is the front view (4 at quadrant 0)
        assert_eq!(world_dir_to_side([0.0, 1.0]), 4);
        assert_eq!(world_side_to_visual(4, 0), 4);
        // moving along +X with the camera looking along +Z: right of the camera, not flipped
        let mut f = Facing::new();
        f.update([1.0, 0.0], 0);
        assert_eq!(f.world_side, 2);
        assert!(!f.flip_x);
        f.update([-1.0, 0.0], 0);
        assert!(f.flip_x);
    }
}
