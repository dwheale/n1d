//! Tray icon (Windows) / menu-bar icon (macOS). Runs the platform event loop on the main thread
//! and the device loop on a background thread.

use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};

use anyhow::Result;
use log::{error, warn};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::autostart;
use crate::daemon::{self, Msg, Status};
use crate::platform;

enum UserEvent {
    Menu(MenuEvent),
    Status(Status),
    DaemonExited,
}

const ICON_SIZE: u32 = 32;

/// A small portrait N1: a rounded body with a 3×5 grid of keys. On macOS it's a template image
/// (black, keys cut out) so the menu bar can tint it for light and dark mode.
fn icon() -> Icon {
    let template = cfg!(target_os = "macos");
    let (body, key) = if template {
        ([0, 0, 0, 255], [0, 0, 0, 0])
    } else {
        ([0x5b, 0x3f, 0xd6, 255], [255, 255, 255, 255])
    };
    let s = ICON_SIZE as i32;
    let (bw, bh, r) = (20, 30, 4);
    let (bx, by) = ((s - bw) / 2, (s - bh) / 2);
    let mut px = vec![0u8; (ICON_SIZE * ICON_SIZE * 4) as usize];
    let mut put = |x: i32, y: i32, c: [u8; 4]| {
        let i = ((y * s + x) * 4) as usize;
        px[i..i + 4].copy_from_slice(&c);
    };
    for y in by..by + bh {
        for x in bx..bx + bw {
            // Round the corners.
            let cx = if x < bx + r {
                bx + r
            } else if x >= bx + bw - r {
                bx + bw - r - 1
            } else {
                x
            };
            let cy = if y < by + r {
                by + r
            } else if y >= by + bh - r {
                by + bh - r - 1
            } else {
                y
            };
            if (x - cx).pow(2) + (y - cy).pow(2) <= r * r {
                put(x, y, body);
            }
        }
    }
    // Keys: 3 columns × 5 rows of 4×4 squares with 2-pixel gaps, below a top margin for the knob row.
    let (kw, gap) = (4, 2);
    let grid_w = 3 * kw + 2 * gap;
    let (kx0, ky0) = (bx + (bw - grid_w) / 2, by + 3);
    for row in 0..5 {
        for col in 0..3 {
            let (x0, y0) = (kx0 + col * (kw + gap), ky0 + row * (kw + gap));
            for y in y0..y0 + kw {
                for x in x0..x0 + kw {
                    put(x, y, key);
                }
            }
        }
    }
    Icon::from_rgba(px, ICON_SIZE, ICON_SIZE).expect("valid icon")
}

/// Run the tray and the device loop. Never returns.
pub fn run(config: PathBuf, cli_config: Option<PathBuf>) -> ! {
    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory); // no Dock icon
    }

    let proxy = Mutex::new(event_loop.create_proxy());
    MenuEvent::set_event_handler(Some(Arc::new(move |e| {
        let _ = proxy.lock().unwrap().send_event(UserEvent::Menu(e));
    })));

    let (tx, rx) = mpsc::channel();
    let proxy = event_loop.create_proxy();
    let daemon_config = config.clone();
    std::thread::spawn(move || {
        let notify = |s: Status| {
            let _ = proxy.send_event(UserEvent::Status(s));
        };
        if let Err(e) = daemon::run(daemon_config, rx, &notify) {
            error!("{e:#}");
        }
        let _ = proxy.send_event(UserEvent::DaemonExited);
    });

    let status = MenuItem::new("Starting…", false, None);
    let layout = MenuItem::new("Layout: …", false, None);
    let edit = MenuItem::new("Edit config", true, None);
    let reload = MenuItem::new("Reload config", true, None);
    let show_log = MenuItem::new("Show log", true, None);
    let login = CheckMenuItem::new("Start at login", true, autostart::is_enabled(), None);
    let quit = MenuItem::new("Quit n1d", true, None);
    let menu = Menu::new();
    let sep = || PredefinedMenuItem::separator();
    if let Err(e) = menu.append_items(&[
        &status,
        &layout,
        &sep(),
        &edit,
        &reload,
        &show_log,
        &sep(),
        &login,
        &sep(),
        &quit,
    ]) {
        error!("building the tray menu: {e}");
    }

    let mut tray: Option<TrayIcon> = None;
    let mut menu = Some(menu);
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            // The icon must be created once the loop is running (required on macOS).
            Event::NewEvents(StartCause::Init) => {
                let builder = TrayIconBuilder::new()
                    .with_menu(Box::new(menu.take().unwrap()))
                    .with_tooltip("n1d");
                #[cfg(target_os = "macos")]
                let builder = builder.with_icon_templated(icon());
                #[cfg(not(target_os = "macos"))]
                let builder = builder.with_icon(icon());
                let built = builder.build();
                match built {
                    Ok(t) => tray = Some(t),
                    Err(e) => warn!("no tray icon ({e}); n1d keeps running without one"),
                }
            }
            Event::UserEvent(UserEvent::Status(s)) => {
                let text = match &s {
                    Status::Waiting => "Waiting for the N1".to_string(),
                    Status::Connected => "N1 connected".to_string(),
                    Status::ConfigError => "Config error (see log)".to_string(),
                    Status::Layout(name) => {
                        layout.set_text(format!("Layout: {name}"));
                        return;
                    }
                };
                status.set_text(&text);
                if let Some(t) = &tray {
                    let _ = t.set_tooltip(Some(format!("n1d: {text}")));
                }
            }
            Event::UserEvent(UserEvent::Menu(e)) => {
                if e.id == *quit.id() {
                    let _ = tx.send(Msg::Quit);
                    *control_flow = ControlFlow::Exit;
                } else if e.id == *reload.id() {
                    let _ = tx.send(Msg::Reload);
                } else if e.id == *edit.id() {
                    report(platform::edit_file(&config));
                } else if e.id == *show_log.id() {
                    report(platform::edit_file(&platform::log_path()));
                } else if e.id == *login.id() {
                    toggle_login(&login, cli_config.as_deref());
                }
            }
            Event::UserEvent(UserEvent::DaemonExited) => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    })
}

fn report(r: Result<()>) {
    if let Err(e) = r {
        warn!("{e:#}");
    }
}

/// Apply the "Start at login" checkbox. From the tray this only changes what happens at the
/// next login; this running copy carries on either way.
fn toggle_login(item: &CheckMenuItem, cli_config: Option<&Path>) {
    let want = item.is_checked();
    let result = if want {
        autostart::enable(cli_config)
    } else {
        autostart::disable()
    };
    if let Err(e) = result {
        warn!("{e:#}");
    }
    item.set_checked(autostart::is_enabled());
}
