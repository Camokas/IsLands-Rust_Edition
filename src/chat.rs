//! In-game chat, like the original (Unity `PlayerChatManager`): T opens it, Enter sends and clears the
//! field (the chat stays open), Esc closes it, Up/Down walk the history, messages fade after 8 s.
//!
//! Commands use the prefix `/rust` (in this version only): `/rust help` lists them. Any other line is
//! echoed as a local message. The logic is pure: the game supplies a [`ChatEnv`] with the world state
//! and gets back [`Effect`]s to apply.
use std::fmt::Write as _;

/// Prefix of the commands of this version.
pub const PREFIX: &str = "/rust";
/// Seconds a message stays in the feed when the chat is closed (`feedLifetime` of the Game scene, 30).
pub const FEED_LIFETIME: f32 = 30.0;
/// Messages kept in the log.
pub const MAX_LINES: usize = 200;
/// Maximum input length (`maxLen` of the Game scene, 64).
pub const MAX_INPUT: usize = 64;
/// Commands of this version, in the order of `/rust help`.
pub const COMMANDS: &[&str] = &["help", "pos", "seed", "stream", "time", "tp", "block", "surface", "flora", "clear"];
/// Arguments suggested after `/rust time`.
pub const TIME_ARGS: &[&str] = &["day", "night", "noon", "midnight", "sunrise", "sunset"];

/// What the game can read for the commands.
pub trait ChatEnv {
    /// Lines describing the player: position, chunk, velocity, grounded state, animator.
    fn status(&self) -> Vec<String>;
    fn block(&self, x: i32, y: i32, z: i32) -> u8;
    fn surface_y(&self, x: i32, z: i32) -> Option<i32>;
    fn seed(&self) -> i32;
    /// Day-night time in [0, 1).
    fn time01(&self) -> f32;
    /// Lines of the streaming state: loaded chunks, pending requests, tree batches.
    fn streaming(&self) -> Vec<String>;
    /// Why a tree or structure does or does not spawn at (x, z) in its chunk.
    fn flora(&self, x: i32, z: i32) -> Vec<String>;
}

/// Changes the game has to apply after a command.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Teleport to (x, z); `y` = None puts the player on the surface.
    Teleport { x: f32, z: f32, y: Option<f32> },
    SetTime(f32),
    ClearLog,
}

pub struct ChatLine {
    pub text: String,
    /// Seconds since the line was added.
    pub age: f32,
}

#[derive(Default)]
pub struct Chat {
    pub open: bool,
    pub input: String,
    pub lines: Vec<ChatLine>,
    history: Vec<String>,
    hist_pos: Option<usize>,
    draft: String,
    tab: usize,
    /// The input text that the last Tab wrote; any other input restarts the hint cycle.
    tab_text: Option<String>,
}

impl Chat {
    pub fn new() -> Chat {
        Chat::default()
    }

    /// Opens the chat (T).
    pub fn open(&mut self) {
        self.open = true;
    }

    /// Closes the chat (Esc); the typed text is kept as a draft.
    pub fn close(&mut self) {
        self.open = false;
        self.hist_pos = None;
    }

    /// Adds a line to the log.
    pub fn push(&mut self, text: impl Into<String>) {
        self.lines.push(ChatLine { text: text.into(), age: 0.0 });
        if self.lines.len() > MAX_LINES {
            let extra = self.lines.len() - MAX_LINES;
            self.lines.drain(0..extra);
        }
    }

    /// Ages the lines (only needed for the feed).
    pub fn tick(&mut self, dt: f32) {
        for l in &mut self.lines {
            l.age += dt;
        }
    }

    /// Texts of the lines that are shown now: all of them while the chat is open, the recent ones otherwise.
    pub fn visible_texts(&self) -> Vec<String> {
        self.lines.iter().filter(|l| self.open || l.age < FEED_LIFETIME).map(|l| l.text.clone()).collect()
    }

    /// Hints under the input (`ChatCommandHints`): command names after `/rust`, arguments after `/rust time`.
    pub fn suggestions(&self) -> Vec<String> {
        let Some(rest) = self.input.strip_prefix(PREFIX) else { return Vec::new() };
        if !rest.is_empty() && !rest.starts_with(' ') {
            return Vec::new();
        }
        let rest = rest.trim_start();
        match rest.split_once(' ') {
            None => COMMANDS.iter().filter(|c| c.starts_with(&rest.to_lowercase())).map(|c| c.to_string()).collect(),
            Some(("time", arg)) if !arg.contains(' ') => TIME_ARGS.iter().filter(|a| a.starts_with(arg)).map(|a| a.to_string()).collect(),
            _ => Vec::new(),
        }
    }

    /// Index of the hint that the last Tab wrote into the input (None before the first Tab).
    pub fn tab_index(&self) -> Option<usize> {
        self.tab.checked_sub(1)
    }

    /// Tab: writes the next hint into the input (`ApplySuggestionToInput`).
    pub fn tab(&mut self) {
        let hints = self.suggestions();
        if hints.is_empty() {
            return;
        }
        if self.tab_text.as_deref() != Some(self.input.as_str()) {
            self.tab = 0;
        }
        let idx = self.tab % hints.len();
        self.tab = idx + 1;
        let hint = hints[idx].clone();
        // "/rust <partial>" completes the command name; "/rust time <partial>" completes the argument
        self.input = match self.input.rfind(' ') {
            Some(i) if self.input[..i].len() > PREFIX.len() => format!("{} {hint}", &self.input[..i]),
            _ => format!("{PREFIX} {hint}"),
        };
        self.tab_text = Some(self.input.clone());
    }

    /// Adds a typed character (ignores control characters and the length limit).
    pub fn type_char(&mut self, c: char) {
        if c.is_control() || self.input.chars().count() >= MAX_INPUT {
            return;
        }
        self.input.push(c);
        self.hist_pos = None;
        self.tab = 0;
    }

    pub fn backspace(&mut self) {
        self.input.pop();
    }

    /// Up arrow: older entry of the history.
    pub fn history_up(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let next = match self.hist_pos {
            None => {
                self.draft = self.input.clone();
                self.history.len() - 1
            }
            Some(0) => 0,
            Some(p) => p - 1,
        };
        self.hist_pos = Some(next);
        self.input = self.history[next].clone();
    }

    /// Down arrow: newer entry, or the draft after the newest.
    pub fn history_down(&mut self) {
        match self.hist_pos {
            None => {}
            Some(p) if p + 1 < self.history.len() => {
                self.hist_pos = Some(p + 1);
                self.input = self.history[p + 1].clone();
            }
            Some(_) => {
                self.hist_pos = None;
                self.input = std::mem::take(&mut self.draft);
            }
        }
    }

    /// Enter: takes the typed text (None if empty) and clears the field.
    pub fn submit(&mut self) -> Option<String> {
        let text = self.input.trim().to_string();
        self.input.clear();
        self.hist_pos = None;
        self.draft.clear();
        if text.is_empty() {
            return None;
        }
        if self.history.last().map_or(true, |h| *h != text) {
            self.history.push(text.clone());
        }
        Some(text)
    }

    /// Handles a submitted line: a `/rust` command, or a plain message echoed locally.
    pub fn handle(&mut self, line: &str, env: &dyn ChatEnv) -> Vec<Effect> {
        if let Some(rest) = line.strip_prefix(PREFIX).filter(|r| r.is_empty() || r.starts_with(' ')) {
            return self.command(rest.trim(), env);
        }
        self.push(format!("Player: {line}"));
        Vec::new()
    }

    /// Runs a command given without the prefix.
    pub fn command(&mut self, rest: &str, env: &dyn ChatEnv) -> Vec<Effect> {
        let mut parts = rest.split_whitespace();
        let name = parts.next().unwrap_or("help").to_lowercase();
        let args: Vec<&str> = parts.collect();
        let mut effects = Vec::new();
        let mut out: Vec<String> = Vec::new();
        match name.as_str() {
            "help" => out.extend(HELP.iter().map(|s| s.to_string())),
            "pos" => out.extend(env.status()),
            "seed" => out.push(format!("seed {}", env.seed())),
            "stream" => out.extend(env.streaming()),
            "time" => match args.first() {
                None => out.push(format!("time {:.3} ({})", env.time01(), clock_text(env.time01()))),
                Some(a) => match parse_time(a) {
                    Some(t) => {
                        out.push(format!("time set to {:.3} ({})", t, clock_text(t)));
                        effects.push(Effect::SetTime(t));
                    }
                    None => out.push("usage: /rust time <0..1 | day | night | noon | midnight | HH:MM>".into()),
                },
            },
            "tp" => match parse_xz_y(&args) {
                Some((x, z, y)) => {
                    out.push(format!("teleport to {x:.1} {z:.1}{}", y.map_or(String::new(), |y| format!(" {y:.1}"))));
                    effects.push(Effect::Teleport { x, z, y });
                }
                None => out.push("usage: /rust tp <x> <z> [y]".into()),
            },
            "block" => match ints(&args, 3) {
                Some(v) => {
                    let b = env.block(v[0], v[1], v[2]);
                    out.push(format!("block at {} {} {}: {} (id {b})", v[0], v[1], v[2], crate::blocks::block_name(b)));
                }
                None => out.push("usage: /rust block <x> <y> <z>".into()),
            },
            "surface" => match ints(&args, 2) {
                Some(v) => match env.surface_y(v[0], v[1]) {
                    Some(y) => out.push(format!("surface at {} {}: y {y}", v[0], v[1])),
                    None => out.push(format!("no solid surface at {} {}", v[0], v[1])),
                },
                None => out.push("usage: /rust surface <x> <z>".into()),
            },
            "flora" => match ints(&args, 2) {
                Some(v) => out.extend(env.flora(v[0], v[1])),
                None => out.push("usage: /rust flora <x> <z>".into()),
            },
            "clear" => effects.push(Effect::ClearLog),
            other => out.push(format!("unknown command: {PREFIX} {other} (type {PREFIX} help)")),
        }
        for l in out {
            self.push(format!("System: {l}"));
        }
        effects
    }
}

const HELP: &[&str] = &[
    "commands of this version (prefix /rust):",
    "  help                    this list",
    "  pos                     position, chunk, velocity, animator",
    "  seed                    world seed",
    "  stream                  loaded chunks, pending requests, batches",
    "  time [t]                show or set the time: 0..1, day, night, noon, midnight, HH:MM",
    "  tp <x> <z> [y]          teleport (y defaults to the surface)",
    "  block <x> <y> <z>       block type at a position",
    "  surface <x> <z>         highest solid block at (x, z)",
    "  flora <x> <z>           why trees and structures spawn or not at (x, z)",
    "  clear                   clear the log",
];

/// "HH:MM" -> 0..1, a name, or a number in [0, 1).
fn parse_time(a: &str) -> Option<f32> {
    match a {
        "day" => return Some(0.5),
        "noon" => return Some(0.5),
        "night" => return Some(0.0),
        "midnight" => return Some(0.0),
        "sunrise" => return Some(0.25),
        "sunset" => return Some(0.75),
        _ => {}
    }
    if let Some((h, m)) = a.split_once(':') {
        let (h, m): (f32, f32) = (h.parse().ok()?, m.parse().ok()?);
        if !(0.0..24.0).contains(&h) || !(0.0..60.0).contains(&m) {
            return None;
        }
        return Some(((h + m / 60.0) / 24.0).rem_euclid(1.0));
    }
    let t: f32 = a.parse().ok()?;
    if !t.is_finite() {
        return None;
    }
    Some(t.rem_euclid(1.0))
}

/// Game clock text of a time01 value (0.0 = 00:00).
pub fn clock_text(t01: f32) -> String {
    let minutes = (t01.rem_euclid(1.0) * 24.0 * 60.0).round() as i32 % (24 * 60);
    let mut s = String::new();
    let _ = write!(s, "{:02}:{:02}", minutes / 60, minutes % 60);
    s
}

fn ints(args: &[&str], n: usize) -> Option<Vec<i32>> {
    if args.len() < n {
        return None;
    }
    args.iter().take(n).map(|a| a.parse::<i32>().ok()).collect()
}

/// `x z [y]` as floats; the height is optional.
fn parse_xz_y(args: &[&str]) -> Option<(f32, f32, Option<f32>)> {
    if args.len() < 2 {
        return None;
    }
    let x: f32 = args[0].parse().ok()?;
    let z: f32 = args[1].parse().ok()?;
    let y = match args.get(2) {
        Some(v) => Some(v.parse().ok()?),
        None => None,
    };
    if !x.is_finite() || !z.is_finite() {
        return None;
    }
    Some((x, z, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Env;
    impl ChatEnv for Env {
        fn status(&self) -> Vec<String> {
            vec!["pos 1 2 3".into()]
        }
        fn block(&self, x: i32, _y: i32, _z: i32) -> u8 {
            if x == 0 { 8 } else { 0 }
        }
        fn surface_y(&self, _x: i32, _z: i32) -> Option<i32> {
            Some(64)
        }
        fn seed(&self) -> i32 {
            42
        }
        fn time01(&self) -> f32 {
            0.5
        }
        fn streaming(&self) -> Vec<String> {
            vec!["chunks 3".into()]
        }
        fn flora(&self, _x: i32, _z: i32) -> Vec<String> {
            vec!["Oak 0: ok".into()]
        }
    }

    #[test]
    fn plain_text_is_a_local_message() {
        let mut c = Chat::new();
        assert!(c.handle("hello", &Env).is_empty());
        assert_eq!(c.lines.last().unwrap().text, "Player: hello");
    }

    #[test]
    fn prefix_must_be_a_whole_word() {
        let mut c = Chat::new();
        c.handle("/rustic", &Env);
        assert_eq!(c.lines.last().unwrap().text, "Player: /rustic");
    }

    #[test]
    fn time_commands() {
        let mut c = Chat::new();
        assert_eq!(c.handle("/rust time 12:30", &Env), vec![Effect::SetTime((12.5) / 24.0)]);
        assert_eq!(c.handle("/rust time night", &Env), vec![Effect::SetTime(0.0)]);
        assert!(c.handle("/rust time 25:00", &Env).is_empty());
    }

    #[test]
    fn teleport_and_clear() {
        let mut c = Chat::new();
        assert_eq!(c.handle("/rust tp 10 -4", &Env), vec![Effect::Teleport { x: 10.0, z: -4.0, y: None }]);
        assert_eq!(c.handle("/rust tp 1 2 3", &Env), vec![Effect::Teleport { x: 1.0, z: 2.0, y: Some(3.0) }]);
        c.push("x");
        assert_eq!(c.handle("/rust clear", &Env), vec![Effect::ClearLog]);
    }

    #[test]
    fn block_and_unknown() {
        let mut c = Chat::new();
        c.handle("/rust block 0 5 0", &Env);
        assert!(c.lines.last().unwrap().text.contains("BrickBlock"));
        c.handle("/rust nope", &Env);
        assert!(c.lines.last().unwrap().text.starts_with("System: unknown command"));
    }

    #[test]
    fn history_walks_back_and_forth() {
        let mut c = Chat::new();
        c.input = "one".into();
        c.submit();
        c.input = "two".into();
        c.submit();
        c.input = "dr".into();
        c.history_up();
        assert_eq!(c.input, "two");
        c.history_up();
        assert_eq!(c.input, "one");
        c.history_down();
        assert_eq!(c.input, "two");
        c.history_down();
        assert_eq!(c.input, "dr");
    }

    #[test]
    fn feed_hides_old_lines_when_closed() {
        let mut c = Chat::new();
        c.push("old");
        c.tick(FEED_LIFETIME + 1.0);
        c.push("new");
        assert_eq!(c.visible_texts(), vec!["new".to_string()]);
        c.open();
        assert_eq!(c.visible_texts(), vec!["old".to_string(), "new".to_string()]);
    }

    #[test]
    fn tab_completes_commands_and_time_arguments() {
        let mut c = Chat::new();
        c.input = "/rust ti".into();
        assert_eq!(c.suggestions(), vec!["time".to_string()]);
        c.tab();
        assert_eq!(c.input, "/rust time");
        c.input = "/rust time n".into();
        assert_eq!(c.suggestions(), vec!["night".to_string(), "noon".to_string()]);
        c.tab();
        assert_eq!(c.input, "/rust time night");
    }

    #[test]
    fn clock_text_formats_minutes() {
        assert_eq!(clock_text(0.25), "06:00");
        assert_eq!(clock_text(0.0), "00:00");
    }
}
