//! The device loop: waits for the N1, initialises it, draws the layout for this machine, runs
//! actions on key and knob events, keeps the session alive, and starts over whenever the device
//! drops off USB (unplugged, USB switch, or watchdog reset).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use hidapi::HidApi;
use log::{error, info, warn};

use crate::actions::{Actions, Effect};
use crate::config::{control_name, Action, Button, Config};
use crate::device::Device;
use crate::protocol::{self, Command, Event, KEY_SIZE, STRIP_SIZE};
use crate::render;

/// Keepalive interval; the device resets itself 35 s after the last command.
const KEEPALIVE: Duration = Duration::from_secs(8);
/// How often to look for the device while it's absent.
const POLL: Duration = Duration::from_secs(1);
/// How often to check the config file for changes.
const RELOAD_CHECK: Duration = Duration::from_secs(2);

/// Requests from the tray (or anything else) to the device loop.
pub enum Msg {
    Reload,
    Quit,
}

/// Reports from the device loop.
#[derive(Clone, Debug)]
pub enum Status {
    Waiting,
    Connected,
    /// The config file has an error; details are in the log.
    ConfigError,
    Layout(String),
}

/// The active layout, rendered and ready to send.
struct Loaded {
    layout: String,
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
    let (layout, controls) = match cfg.select(&host, os) {
        Some(layout) => {
            info!("using layout {:?} (host {host}, {os})", layout.name);
            (layout.name.clone(), &layout.controls)
        }
        None => {
            warn!("no layout matches host {host} ({os}); the device stays blank");
            ("(none)".to_string(), &empty)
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
        layout,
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

/// Why a session ended without an error.
enum Ended {
    Quit,
}

struct Daemon<'a> {
    path: PathBuf,
    loaded: Loaded,
    brightness: u8,
    actions: Actions,
    notify: &'a dyn Fn(Status),
}

impl Daemon<'_> {
    /// Reload the config. Returns whether anything changed (an error keeps the old config).
    fn reload(&mut self) -> bool {
        match load(&self.path) {
            Ok(new) => {
                if new.brightness != self.loaded.brightness {
                    self.brightness = new.brightness;
                }
                self.loaded = new;
                (self.notify)(Status::Layout(self.loaded.layout.clone()));
                true
            }
            Err(e) => {
                error!("config not reloaded: {e:#}");
                (self.notify)(Status::ConfigError);
                self.loaded.modified = modified(&self.path);
                false
            }
        }
    }

    fn redraw(&self, dev: &Device) -> Result<()> {
        dev.send(Command::Brightness(self.brightness))?;
        draw(dev, &self.loaded)
    }

    /// Run one connected session until the device goes away (`Err`) or a quit is requested.
    fn session(&mut self, dev: &Device, rx: &Receiver<Msg>) -> Result<Ended> {
        dev.start_session()?;
        self.redraw(dev)?;
        info!("device ready");
        (self.notify)(Status::Connected);

        let mut last_keepalive = Instant::now();
        let mut last_reload_check = Instant::now();
        loop {
            if let Some(event) = dev.read_event(100)? {
                self.handle(dev, event)?;
            }
            match rx.try_recv() {
                Ok(Msg::Quit) | Err(TryRecvError::Disconnected) => return Ok(Ended::Quit),
                Ok(Msg::Reload) => {
                    if self.reload() {
                        info!("config reloaded; redrawing");
                        self.redraw(dev)?;
                    }
                }
                Err(TryRecvError::Empty) => {}
            }
            if last_keepalive.elapsed() >= KEEPALIVE {
                dev.send(Command::Connect)?;
                last_keepalive = Instant::now();
            }
            if last_reload_check.elapsed() >= RELOAD_CHECK {
                last_reload_check = Instant::now();
                if modified(&self.path) != self.loaded.modified && self.reload() {
                    info!("config changed; redrawing");
                    self.redraw(dev)?;
                }
            }
        }
    }

    fn handle(&mut self, dev: &Device, event: Event) -> Result<()> {
        let control = match event {
            Event::Press(c) | Event::Turn(c) => c,
            Event::Release(_) => return Ok(()),
        };
        let Some(action) = self.loaded.actions.get(&control_name(control)) else {
            return Ok(());
        };
        match self.actions.run(action) {
            Ok(Effect::Brightness(step)) => {
                self.brightness = (self.brightness as i16 + step as i16).clamp(0, 100) as u8;
                dev.send(Command::Brightness(self.brightness))?;
            }
            Ok(Effect::None) => {}
            Err(e) => warn!("action for {}: {e:#}", control_name(control)),
        }
        Ok(())
    }
}

/// Run until `Msg::Quit` arrives (or every sender is dropped). Reports progress to `notify`.
pub fn run(path: PathBuf, rx: Receiver<Msg>, notify: &dyn Fn(Status)) -> Result<()> {
    // A broken config at start-up waits for a fix rather than exiting.
    let loaded = loop {
        match load(&path) {
            Ok(l) => break l,
            Err(e) => {
                error!("{e:#}");
                notify(Status::ConfigError);
                let seen = modified(&path);
                loop {
                    match rx.recv_timeout(RELOAD_CHECK) {
                        Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                        Ok(Msg::Reload) => break,
                        Err(RecvTimeoutError::Timeout) if modified(&path) != seen => break,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                }
            }
        }
    };
    notify(Status::Layout(loaded.layout.clone()));
    let mut d = Daemon {
        brightness: loaded.brightness,
        path,
        loaded,
        actions: Actions::new(),
        notify,
    };
    let mut api = HidApi::new().context("starting hidapi")?;

    info!("waiting for the N1");
    notify(Status::Waiting);
    loop {
        match Device::open(&mut api) {
            Ok(Some(dev)) => {
                info!("N1 connected");
                match d.session(&dev, &rx) {
                    Ok(Ended::Quit) => return Ok(()),
                    Err(e) => {
                        warn!("N1 disconnected: {e:#}");
                        notify(Status::Waiting);
                    }
                }
            }
            Ok(None) => {}
            Err(e) => warn!("{e:#}"),
        }
        match rx.recv_timeout(POLL) {
            Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(Msg::Reload) => {
                d.reload();
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        // Pick up config edits made while the device was away.
        if modified(&d.path) != d.loaded.modified {
            d.reload();
        }
    }
}
