//! Runs button actions on the host.

use std::process::Command as Process;

use anyhow::{bail, Context, Result};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};

use crate::config::Action;

pub struct Actions {
    enigo: Option<Enigo>,
}

/// What the caller must do on the device after an action.
pub enum Effect {
    None,
    /// Change brightness by this many percent.
    Brightness(i8),
}

impl Actions {
    pub fn new() -> Actions {
        Actions { enigo: None }
    }

    /// Created on first use: on macOS this is what triggers the Accessibility prompt.
    fn enigo(&mut self) -> Result<&mut Enigo> {
        if self.enigo.is_none() {
            self.enigo = Some(Enigo::new(&Settings::default()).context("starting keyboard input")?);
        }
        Ok(self.enigo.as_mut().unwrap())
    }

    pub fn run(&mut self, action: &Action) -> Result<Effect> {
        match action {
            Action::Keys { keys } => {
                let combo = parse_combo(keys)?;
                let enigo = self.enigo()?;
                let (mods, key) = combo.split_at(combo.len() - 1);
                for m in mods {
                    enigo.key(*m, Direction::Press)?;
                }
                let result = enigo.key(key[0], Direction::Click);
                for m in mods.iter().rev() {
                    enigo.key(*m, Direction::Release)?;
                }
                result?;
            }
            Action::Media { key } => {
                let k = media_key(key)?;
                self.enigo()?.key(k, Direction::Click)?;
            }
            Action::Text { text } => self.enigo()?.text(text)?,
            Action::Run { command, args } => {
                Process::new(command)
                    .args(args)
                    .spawn()
                    .with_context(|| format!("starting {command}"))?;
            }
            Action::Open { target } => open(target)?,
            Action::Brightness { step } => return Ok(Effect::Brightness(*step)),
        }
        Ok(Effect::None)
    }
}

fn open(target: &str) -> Result<()> {
    #[cfg(target_os = "windows")]
    let child = Process::new("explorer").arg(target).spawn();
    #[cfg(target_os = "macos")]
    let child = Process::new("open").arg(target).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let child = Process::new("xdg-open").arg(target).spawn();
    child.with_context(|| format!("opening {target}"))?;
    Ok(())
}

fn media_key(name: &str) -> Result<Key> {
    Ok(match name {
        "play_pause" => Key::MediaPlayPause,
        "next" => Key::MediaNextTrack,
        "previous" => Key::MediaPrevTrack,
        "mute" => Key::VolumeMute,
        "volume_up" => Key::VolumeUp,
        "volume_down" => Key::VolumeDown,
        _ => bail!("unknown media key {name:?}"),
    })
}

/// Parse `"ctrl+shift+m"` into keys; the last one is the key to press, the rest are held.
pub fn parse_combo(s: &str) -> Result<Vec<Key>> {
    let keys = s
        .split('+')
        .map(|part| parse_key(part.trim()))
        .collect::<Result<Vec<_>>>()?;
    if keys.is_empty() {
        bail!("empty key combination");
    }
    Ok(keys)
}

fn parse_key(name: &str) -> Result<Key> {
    let lower = name.to_ascii_lowercase();
    Ok(match lower.as_str() {
        "ctrl" | "control" => Key::Control,
        "shift" => Key::Shift,
        "alt" | "option" => Key::Alt,
        "cmd" | "win" | "super" | "meta" => Key::Meta,
        "enter" | "return" => Key::Return,
        "esc" | "escape" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        _ => {
            let mut chars = lower.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Key::Unicode(c),
                _ => bail!("unknown key {name:?}"),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos() {
        assert_eq!(
            parse_combo("ctrl+shift+m").unwrap(),
            vec![Key::Control, Key::Shift, Key::Unicode('m')]
        );
        assert_eq!(
            parse_combo("Cmd + Space").unwrap(),
            vec![Key::Meta, Key::Space]
        );
        assert_eq!(parse_combo("f5").unwrap(), vec![Key::F5]);
        assert!(parse_combo("ctrl+bogus").is_err());
        assert!(parse_combo("").is_err());
    }
}
