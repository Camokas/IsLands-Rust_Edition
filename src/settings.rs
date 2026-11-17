//! Game settings with the same names and defaults as `SettingsSaver.GameSettings` in the original game.
//! Only the options the port can act on are kept here (see `menu.rs`); the others (Sound, Pre-generated
//! Area, Wait All Chunks, Structures and NPC distances, Music Panel, Language) come back when their systems exist.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct GameSettings {
    pub fullscreen: bool,
    #[serde(rename = "VSync")]
    pub v_sync: bool,
    /// Slider 2..64 in the original; the value 1 is also accepted by `normalize`.
    pub draw_distance: i32,
    /// 0..1 in steps of 0.1.
    pub grass_draw_dist: f32,
    /// 1..1000 in the original; 1000 means "No limit".
    #[serde(rename = "FPSLimit")]
    pub fps_limit: i32,
    pub fog: bool,
    /// Canvas scale: the UI reference width is 1920 / UIScale.
    #[serde(rename = "UIScale")]
    pub ui_scale: f32,
    /// Rust tab: far plane of the camera in blocks (the original camera uses 1000)
    pub far_plane: f32,
    /// Rust tab: new chunks fade in out of the mist (off: they simply appear)
    pub chunk_fade_in: bool,
    /// The options below are shown like the original; the port does not act on them yet.
    pub pregenerated_area: i32,
    pub wait_all_chunks: bool,
    pub structures_draw_dist: f32,
    pub npc_draw_distance: f32,
    pub music_panel: bool,
    pub language_code: String,
    pub total_volume: f32,
    #[serde(rename = "UIVolume")]
    pub ui_volume: f32,
    pub game_volume: f32,
    pub music_volume: f32,
}

impl Default for GameSettings {
    fn default() -> Self {
        GameSettings {
            fullscreen: true,
            v_sync: true,
            draw_distance: 16,
            grass_draw_dist: 0.5,
            fps_limit: 1000,
            fog: true,
            ui_scale: 0.8,
            far_plane: 1000.0,
            chunk_fade_in: true,
            pregenerated_area: 4,
            wait_all_chunks: true,
            structures_draw_dist: 0.5,
            npc_draw_distance: 0.3,
            music_panel: true,
            language_code: "en".to_string(),
            total_volume: 0.5,
            ui_volume: 0.5,
            game_volume: 0.5,
            music_volume: 0.5,
        }
    }
}

impl GameSettings {
    /// Clamps every value to the range of its control and rounds it the way the original does.
    pub fn normalize(&mut self) {
        // the original slider ends at 64; the Rust tab accepts any number (nothing past ~70 chunks is visible anyway)
        self.draw_distance = self.draw_distance.clamp(1, 1024);
        self.grass_draw_dist = ((self.grass_draw_dist.clamp(0.0, 1.0)) * 10.0).round() / 10.0;
        self.fps_limit = self.fps_limit.clamp(1, 1000);
        self.ui_scale = normalize_ui_scale(self.ui_scale);
        self.far_plane = self.far_plane.clamp(crate::cull::FAR_PLANE_MIN, crate::cull::FAR_PLANE_MAX).round();
        self.pregenerated_area = self.pregenerated_area.clamp(0, 16);
        self.structures_draw_dist = round1(self.structures_draw_dist);
        self.npc_draw_distance = round1(self.npc_draw_distance);
        self.total_volume = self.total_volume.clamp(0.0, 1.0);
        self.ui_volume = self.ui_volume.clamp(0.0, 1.0);
        self.game_volume = self.game_volume.clamp(0.0, 1.0);
        self.music_volume = self.music_volume.clamp(0.0, 1.0);
    }

    /// Frame cap in frames per second, or `None` for "No limit".
    pub fn frame_cap(&self) -> Option<f32> {
        if self.fps_limit >= 1000 { None } else { Some(self.fps_limit as f32) }
    }
}

fn round1(v: f32) -> f32 {
    (v.clamp(0.0, 1.0) * 10.0).round() / 10.0
}

/// `NormalizeUIScale`: clamp to 0.1..2 and round to steps of 0.05.
pub fn normalize_ui_scale(v: f32) -> f32 {
    (v.clamp(0.1, 2.0) * 20.0).round() / 20.0
}

/// File next to the other user data of the port (`%APPDATA%\IsLands Rust Edition\GameSettings.json`).
pub fn settings_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("IsLands Rust Edition").join("GameSettings.json"))
}

/// Reads the settings; a missing or broken file gives the defaults.
pub fn load() -> GameSettings {
    let mut s = settings_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<GameSettings>(&t).ok())
        .unwrap_or_default();
    s.normalize();
    s
}

/// Writes the settings as JSON; errors are reported on stderr and otherwise ignored.
pub fn save(s: &GameSettings) {
    let Some(path) = settings_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match serde_json::to_string_pretty(s) {
        Ok(text) => {
            if let Err(e) = std::fs::write(&path, text) {
                eprintln!("settings: cannot write {}: {e}", path.display());
            }
        }
        Err(e) => eprintln!("settings: cannot encode: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_original() {
        let d = GameSettings::default();
        assert!(d.fullscreen && d.v_sync && d.fog);
        assert_eq!((d.draw_distance, d.fps_limit), (16, 1000));
        assert_eq!(d.grass_draw_dist, 0.5);
        assert_eq!(d.ui_scale, 0.8);
        assert_eq!(d.frame_cap(), None);
    }

    #[test]
    fn json_uses_the_original_field_names() {
        let text = serde_json::to_string(&GameSettings::default()).unwrap();
        for key in ["\"Fullscreen\"", "\"VSync\"", "\"DrawDistance\"", "\"GrassDrawDist\"", "\"FPSLimit\"", "\"Fog\"", "\"UIScale\"", "\"FarPlane\"", "\"ChunkFadeIn\""] {
            assert!(text.contains(key), "{key} missing in {text}");
        }
        let back: GameSettings = serde_json::from_str(&text).unwrap();
        assert_eq!(back, GameSettings::default());
    }

    #[test]
    fn missing_fields_take_defaults_and_values_are_clamped() {
        let mut s: GameSettings = serde_json::from_str(r#"{"DrawDistance": 5000, "GrassDrawDist": 0.37, "UIScale": 5.0}"#).unwrap();
        assert!(s.fullscreen);
        s.normalize();
        assert_eq!(s.draw_distance, 1024);
        assert_eq!(s.grass_draw_dist, 0.4);
        assert_eq!(s.ui_scale, 2.0);
    }

    #[test]
    fn original_option_names_round_trip() {
        let text = serde_json::to_string(&GameSettings::default()).unwrap();
        for key in ["\"PregeneratedArea\"", "\"WaitAllChunks\"", "\"StructuresDrawDist\"", "\"NpcDrawDistance\"", "\"MusicPanel\"", "\"LanguageCode\"", "\"TotalVolume\"", "\"UIVolume\"", "\"GameVolume\"", "\"MusicVolume\""] {
            assert!(text.contains(key), "{key} missing");
        }
    }

    #[test]
    fn ui_scale_rounds_to_twentieths() {
        assert_eq!(normalize_ui_scale(0.83), 0.85);
        assert_eq!(normalize_ui_scale(0.0), 0.1);
    }
}
