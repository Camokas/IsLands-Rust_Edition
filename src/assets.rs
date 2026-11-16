//! Runtime asset manifest: texture atlases with sprite rectangles and animation clips exported from Unity.
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Deserialize, Clone, Debug)]
pub struct SpriteRect {
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub px: f32,
    pub py: f32,
    pub ppu: f32,
}

#[derive(Deserialize, Clone, Debug)]
pub struct TextureEntry {
    pub path: String,
    pub png: String,
    pub w: u32,
    pub h: u32,
    pub filter: String,
    #[serde(default)]
    pub sprites: Vec<SpriteRect>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Frame {
    pub t: f32,
    pub sprite: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct SpriteTrack {
    pub path: String,
    pub prop: String,
    pub frames: Vec<Frame>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Clip {
    pub path: String,
    pub name: String,
    pub fps: f32,
    pub length: f32,
    #[serde(rename = "loop")]
    pub looping: bool,
    #[serde(default)]
    pub sprites: Vec<SpriteTrack>,
}

impl Clip {
    /// Sprite name shown at time `t` (seconds). Loops if the clip loops.
    pub fn sprite_at(&self, t: f32) -> Option<&str> {
        let track = self.sprites.first()?;
        if track.frames.is_empty() {
            return None;
        }
        let mut tt = t;
        if self.looping && self.length > 0.0 {
            tt = t.rem_euclid(self.length);
        }
        let mut cur = &track.frames[0];
        for f in &track.frames {
            if f.t <= tt {
                cur = f;
            } else {
                break;
            }
        }
        Some(cur.sprite.as_str())
    }
}

pub struct Assets {
    pub dir: PathBuf,
    pub textures: Vec<TextureEntry>,
    pub clips: HashMap<String, Clip>,
}

impl Assets {
    /// Looks for the assets folder: `--assets <dir>`, `<exe dir>/assets`, or the dev export folder.
    pub fn locate() -> Option<PathBuf> {
        let args: Vec<String> = std::env::args().collect();
        if let Some(i) = args.iter().position(|a| a == "--assets") {
            if let Some(p) = args.get(i + 1) {
                return Some(PathBuf::from(p));
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(d) = exe.parent() {
                let p = d.join("assets");
                if p.join("textures.json").exists() {
                    return Some(p);
                }
            }
        }
        // development runs: the export folder inside this repository
        let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("export");
        if dev.join("textures.json").exists() {
            return Some(dev);
        }
        None
    }

    pub fn load(dir: &Path) -> Option<Assets> {
        let tex: Vec<TextureEntry> = serde_json::from_str(&std::fs::read_to_string(dir.join("textures.json")).ok()?).ok()?;
        let clips_v: Vec<Clip> = serde_json::from_str(&std::fs::read_to_string(dir.join("animations.json")).ok()?).ok()?;
        let mut clips = HashMap::new();
        for c in clips_v {
            clips.insert(c.name.clone(), c);
        }
        Some(Assets { dir: dir.to_path_buf(), textures: tex, clips })
    }

    pub fn texture_by_png(&self, png: &str) -> Option<&TextureEntry> {
        self.textures.iter().find(|t| t.png == png)
    }

    pub fn texture_path(&self, t: &TextureEntry) -> PathBuf {
        self.dir.join("textures").join(&t.png)
    }
}

#[cfg(test)]
mod load_check {
    use super::*;
    #[test]
    fn export_parses() {
        let s = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/export/textures.json")).unwrap();
        let r: Result<Vec<TextureEntry>, _> = serde_json::from_str(&s);
        if let Err(e) = &r { println!("TEXTURES ERR: {e}"); }
        let a: Result<Vec<Clip>, _> = serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/export/animations.json")).unwrap());
        if let Err(e) = &a { println!("ANIMS ERR: {e}"); }
        assert!(r.is_ok() && a.is_ok());
    }
}