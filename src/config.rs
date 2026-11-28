//! Config file: global settings plus layouts, each matched on hostname and/or OS.
//!
//! ```toml
//! brightness = 60
//!
//! [[layout]]
//! name = "work"
//! hostname = "WORK-PC"        # optional, case-insensitive
//! os = "windows"              # optional: "windows" or "macos"
//!
//! [layout.controls.key1]
//! label = "Mute"
//! color = "#802020"
//! image = "icons/mute.png"    # relative to this file
//! action = { type = "media", key = "mute" }
//! ```
//!
//! The first layout whose rules all match wins; a layout without rules matches anything.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

use crate::protocol::Control;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Device brightness in percent at start-up.
    #[serde(default = "default_brightness")]
    pub brightness: u8,
    /// Font file for labels; a system font is used when unset.
    pub font: Option<PathBuf>,
    #[serde(default, rename = "layout")]
    pub layouts: Vec<Layout>,
}

fn default_brightness() -> u8 {
    60
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub name: String,
    pub hostname: Option<String>,
    pub os: Option<String>,
    #[serde(default)]
    pub controls: HashMap<String, Button>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Button {
    pub label: Option<String>,
    /// Background colour, `#rrggbb`.
    pub color: Option<String>,
    /// Label colour, `#rrggbb` (default white).
    pub text_color: Option<String>,
    pub image: Option<PathBuf>,
    pub action: Option<Action>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// A key combination such as `"ctrl+shift+m"`.
    Keys { keys: String },
    /// `play_pause`, `next`, `previous`, `mute`, `volume_up`, `volume_down`.
    Media { key: String },
    /// Type a string.
    Text { text: String },
    /// Start a program.
    Run {
        command: String,
        #[serde(default)]
        args: Vec<String>,
    },
    /// Open a URL, file or folder with its default app.
    Open { target: String },
    /// Change device brightness by `step` percent (negative to dim).
    Brightness { step: i8 },
}

/// Name used for a control in the config file.
pub fn control_name(c: Control) -> String {
    match c {
        Control::Key(n) => format!("key{n}"),
        Control::Extra1 => "extra1".into(),
        Control::Extra2 => "extra2".into(),
        Control::KnobPress => "knob_press".into(),
        Control::KnobLeft => "knob_left".into(),
        Control::KnobRight => "knob_right".into(),
    }
}

/// Valid control names: keys and strip slots have images; keys, extras and knob have actions.
fn valid_control(name: &str) -> bool {
    let num = |prefix: &str, max: u8| {
        name.strip_prefix(prefix)
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (1..=max).contains(&n))
    };
    num("key", 15)
        || num("strip", 3)
        || matches!(
            name,
            "extra1" | "extra2" | "knob_press" | "knob_left" | "knob_right"
        )
}

pub fn default_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("n1d")
        .join("config.toml")
}

impl Config {
    pub fn load(path: &Path) -> Result<Config> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut cfg: Config =
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        let base = path.parent().unwrap_or(Path::new("."));
        if cfg.brightness > 100 {
            bail!("brightness must be 0-100");
        }
        for layout in &mut cfg.layouts {
            for (name, button) in &mut layout.controls {
                if !valid_control(name) {
                    bail!("layout {:?}: unknown control {name:?}", layout.name);
                }
                if let Some(img) = &button.image {
                    button.image = Some(base.join(img));
                }
            }
        }
        if let Some(font) = &cfg.font {
            cfg.font = Some(base.join(font));
        }
        Ok(cfg)
    }

    /// The first layout matching this machine.
    pub fn select(&self, hostname: &str, os: &str) -> Option<&Layout> {
        self.layouts.iter().find(|l| {
            l.hostname
                .as_deref()
                .is_none_or(|h| h.eq_ignore_ascii_case(hostname))
                && l.os.as_deref().is_none_or(|o| o.eq_ignore_ascii_case(os))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"
        brightness = 40
        [[layout]]
        name = "mac"
        os = "macos"
        [[layout]]
        name = "work"
        hostname = "WORK-PC"
        [layout.controls.key1]
        label = "Mute"
        action = { type = "media", key = "mute" }
        [layout.controls.knob_left]
        action = { type = "brightness", step = -10 }
        [[layout]]
        name = "fallback"
    "##;

    #[test]
    fn selects_first_matching_layout() {
        let cfg: Config = toml::from_str(SAMPLE).unwrap();
        assert_eq!(cfg.brightness, 40);
        assert_eq!(cfg.select("anything", "macos").unwrap().name, "mac");
        assert_eq!(cfg.select("work-pc", "windows").unwrap().name, "work");
        assert_eq!(cfg.select("home-pc", "windows").unwrap().name, "fallback");
        let work = cfg.select("WORK-PC", "windows").unwrap();
        assert_eq!(
            work.controls["key1"].action,
            Some(Action::Media { key: "mute".into() })
        );
        assert_eq!(
            work.controls["knob_left"].action,
            Some(Action::Brightness { step: -10 })
        );
    }

    #[test]
    fn control_names() {
        for name in [
            "key1",
            "key15",
            "strip3",
            "extra2",
            "knob_press",
            "knob_right",
        ] {
            assert!(valid_control(name), "{name}");
        }
        for name in ["key0", "key16", "strip4", "knob", "Key1"] {
            assert!(!valid_control(name), "{name}");
        }
        assert_eq!(control_name(Control::Key(7)), "key7");
    }
}
