//! n1d: driver daemon for the VSDinside N1 stream controller (USB 5548:1002).
//!
//! Waits for the device, initialises it, draws the layout for this machine, runs actions on
//! key and knob events, keeps the session alive, and starts over whenever the device drops off
//! USB (unplugged, USB switch, or watchdog reset).

mod actions;
mod config;
mod device;
mod protocol;
mod render;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{bail, Context, Result};
use hidapi::HidApi;
use log::{error, info, warn};

use actions::{Actions, Effect};
use config::{control_name, Action, Button, Config};
use device::Device;
use protocol::{Command, Event, KEY_SIZE, STRIP_SIZE};

/// Keepalive interval; the device resets itself 35 s after the last command.
const KEEPALIVE: Duration = Duration::from_secs(8);
/// How often to look for the device while it's absent.
const POLL: Duration = Duration::from_secs(1);
/// How often to check the config file for changes.
const RELOAD_CHECK: Duration = Duration::from_secs(2);

const EXAMPLE_CONFIG: &str = include_str!("../examples/config.toml");

/// The active layout, rendered and ready to send.
struct Loaded {
    images: Vec<(u8, Vec<u8>)>,
    actions: HashMap<String, Action>,
    brightness: u8,
    modified: Option<SystemTime>,
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn load(path: &Path) -> Result<Loaded> {
    let cfg = Config::load(path)?;
    let host = gethostname::gethostname().to_string_lossy().into_owned();
    let os = std::env::consts::OS;
    let empty = HashMap::new();
    let controls = match cfg.select(&host, os) {
        Some(layout) => {
            info!("using layout {:?} (host {host}, {os})", layout.name);
            &layout.controls
        }
        None => {
            warn!("no layout matches host {host} ({os}); the device stays blank");
            &empty
        }
    };

    let font = render::load_font(cfg.font.as_deref())?;
    let mut images = Vec::new();
    let targets = (1..=15u8)
        .map(|n| (format!("key{n}"), protocol::key_target(n), KEY_SIZE))
        .chain((1..=3u8).map(|n| (format!("strip{n}"), protocol::strip_target(n), STRIP_SIZE)));
    for (name, target, size) in targets {
        if let Some(button) = controls.get(&name).filter(|b| has_picture(b)) {
            let jpeg =
                render::render(button, size, &font).with_context(|| format!("drawing {name}"))?;
            images.push((target, jpeg));
        }
    }
    let actions = controls
        .iter()
        .filter_map(|(name, b)| b.action.clone().map(|a| (name.clone(), a)))
        .collect();
    Ok(Loaded {
        images,
        actions,
        brightness: cfg.brightness,
        modified: modified(path),
    })
}

fn has_picture(b: &Button) -> bool {
    b.label.is_some() || b.color.is_some() || b.image.is_some()
}

fn draw(dev: &Device, loaded: &Loaded) -> Result<()> {
    dev.send(Command::Clear(None))?;
    dev.send(Command::Commit)?;
    for (target, jpeg) in &loaded.images {
        dev.set_image(*target, jpeg)?;
    }
    Ok(())
}

/// Run one connected session until the device goes away (returns the error that ended it).
fn session(
    dev: &Device,
    path: &Path,
    loaded: &mut Loaded,
    brightness: &mut u8,
    actions: &mut Actions,
) -> Result<()> {
    dev.start_session()?;
    dev.send(Command::Brightness(*brightness))?;
    draw(dev, loaded)?;
    info!("device ready");

    let mut last_keepalive = Instant::now();
    let mut last_reload_check = Instant::now();
    loop {
        if let Some(event) = dev.read_event(100)? {
            let control = match event {
                Event::Press(c) | Event::Turn(c) => Some(c),
                Event::Release(_) => None,
            };
            if let Some(action) = control.and_then(|c| loaded.actions.get(&control_name(c))) {
                match actions.run(action) {
                    Ok(Effect::Brightness(step)) => {
                        *brightness = (*brightness as i16 + step as i16).clamp(0, 100) as u8;
                        dev.send(Command::Brightness(*brightness))?;
                    }
                    Ok(Effect::None) => {}
                    Err(e) => warn!("action for {}: {e:#}", control_name(control.unwrap())),
                }
            }
        }
        if last_keepalive.elapsed() >= KEEPALIVE {
            dev.send(Command::Connect)?;
            last_keepalive = Instant::now();
        }
        if last_reload_check.elapsed() >= RELOAD_CHECK {
            last_reload_check = Instant::now();
            if modified(path) != loaded.modified {
                match load(path) {
                    Ok(new) => {
                        info!("config changed; redrawing");
                        if new.brightness != loaded.brightness {
                            *brightness = new.brightness;
                            dev.send(Command::Brightness(*brightness))?;
                        }
                        *loaded = new;
                        draw(dev, loaded)?;
                    }
                    Err(e) => {
                        error!("config not reloaded: {e:#}");
                        loaded.modified = modified(path);
                    }
                }
            }
        }
    }
}

fn config_path() -> Result<PathBuf> {
    let mut args = std::env::args().skip(1);
    let mut path = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-c" | "--config" => {
                path = Some(PathBuf::from(args.next().context("--config needs a path")?))
            }
            "-h" | "--help" => {
                println!(
                    "usage: n1d [--config PATH]\n\ndefault config: {}",
                    config::default_path().display()
                );
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("n1d {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            other => bail!("unknown argument {other:?} (try --help)"),
        }
    }
    let path = path.unwrap_or_else(config::default_path);
    if !path.exists() {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        std::fs::write(&path, EXAMPLE_CONFIG)
            .with_context(|| format!("writing {}", path.display()))?;
        info!("wrote a starter config to {}", path.display());
    }
    Ok(path)
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let path = config_path()?;
    info!("config: {}", path.display());
    let mut loaded = load(&path)?;
    let mut brightness = loaded.brightness;
    let mut actions = Actions::new();
    let mut api = HidApi::new().context("starting hidapi")?;

    info!("waiting for the N1");
    loop {
        match Device::open(&mut api) {
            Ok(Some(dev)) => {
                info!("N1 connected");
                if let Err(e) = session(&dev, &path, &mut loaded, &mut brightness, &mut actions) {
                    warn!("N1 disconnected: {e:#}");
                }
            }
            Ok(None) => {}
            Err(e) => warn!("{e:#}"),
        }
        sleep(POLL);
        // Pick up config edits made while the device was away.
        if modified(&path) != loaded.modified {
            match load(&path) {
                Ok(new) => {
                    brightness = new.brightness;
                    loaded = new;
                }
                Err(e) => {
                    error!("config not reloaded: {e:#}");
                    loaded.modified = modified(&path);
                }
            }
        }
    }
}
