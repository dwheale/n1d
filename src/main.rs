//! n1d: driver daemon for the VSDinside N1 stream controller (USB 5548:1002).
//!
//! `n1d` runs in the background with a tray / menu-bar icon; `n1d install` makes it start at
//! login. See `n1d --help`.

// No console window on Windows; command-line uses attach to the parent terminal instead.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod actions;
mod autostart;
mod config;
mod daemon;
mod device;
mod platform;
mod protocol;
mod render;
mod tray;

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use anyhow::{bail, Context, Result};
use log::info;

const EXAMPLE_CONFIG: &str = include_str!("../examples/config.toml");

const HELP: &str = "\
n1d: driver for the VSDinside N1 stream controller

usage:
  n1d [--config PATH] [--foreground] [--no-tray]
  n1d install [--config PATH]     start n1d at login, and start it now
  n1d uninstall                   stop starting n1d at login
  n1d --help | --version

options:
  -c, --config PATH   config file (default: see below)
  -f, --foreground    log to a console instead of the log file
      --no-tray       run without the tray / menu-bar icon";

enum Mode {
    Run { foreground: bool, tray: bool },
    Install,
    Uninstall,
}

struct Args {
    mode: Mode,
    /// `--config` as given on the command line, if any.
    config: Option<PathBuf>,
}

fn parse_args() -> Result<Args> {
    let mut args = std::env::args().skip(1).peekable();
    let mode_word = args.next_if(|a| a == "install" || a == "uninstall");
    let (mut config, mut foreground, mut tray) = (None, false, true);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-c" | "--config" => {
                config = Some(PathBuf::from(args.next().context("--config needs a path")?))
            }
            "-f" | "--foreground" => foreground = true,
            "--no-tray" => tray = false,
            "-h" | "--help" => {
                platform::attach_parent_console();
                println!(
                    "{HELP}\n\ndefault config: {}\nlog file: {}",
                    config::default_path().display(),
                    platform::log_path().display()
                );
                std::process::exit(0);
            }
            "-V" | "--version" => {
                platform::attach_parent_console();
                println!("n1d {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            other => bail!("unknown argument {other:?} (try --help)"),
        }
    }
    let mode = match mode_word.as_deref() {
        Some("install") => Mode::Install,
        Some("uninstall") => Mode::Uninstall,
        _ => Mode::Run { foreground, tray },
    };
    Ok(Args { mode, config })
}

/// The config file to use, writing a starter one if it doesn't exist yet.
fn ensure_config(cli: Option<&Path>) -> Result<PathBuf> {
    let path = cli
        .map(Path::to_path_buf)
        .unwrap_or_else(config::default_path);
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

fn install(cli_config: Option<&Path>) -> Result<()> {
    let path = ensure_config(cli_config)?;
    autostart::enable(cli_config)?;
    let exe = std::env::current_exe()?;
    println!("n1d will start at login from {}", exe.display());
    println!("config: {}", path.display());
    // Start it now unless a copy is already running.
    if platform::instance_lock()?.is_some() {
        autostart::start_now(cli_config)?;
        println!("n1d started; look for its icon in the tray / menu bar");
    } else {
        println!("n1d is already running");
    }
    Ok(())
}

fn uninstall() -> Result<()> {
    autostart::stop_now();
    autostart::disable()?;
    println!("n1d will no longer start at login");
    if cfg!(windows) {
        println!("a running n1d keeps running until you quit it from the tray");
    }
    Ok(())
}

fn main() -> Result<()> {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            platform::attach_parent_console();
            return Err(e);
        }
    };
    let (foreground, tray) = match args.mode {
        Mode::Install | Mode::Uninstall => {
            platform::attach_parent_console();
            env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
                .init();
            return match args.mode {
                Mode::Install => install(args.config.as_deref()),
                _ => uninstall(),
            };
        }
        Mode::Run { foreground, tray } => (foreground, tray),
    };

    if foreground {
        platform::open_console();
    }
    platform::init_logging(foreground)?;
    let Some(_lock) = platform::instance_lock()? else {
        info!("n1d is already running; exiting");
        return Ok(());
    };
    info!("n1d {} starting", env!("CARGO_PKG_VERSION"));
    let path = ensure_config(args.config.as_deref())?;
    info!("config: {}", path.display());

    if tray {
        tray::run(path, args.config);
    }
    // Without a tray, run until the process is stopped; the sender is never used.
    let (_tx, rx) = mpsc::channel();
    daemon::run(path, rx, &|_| {})
}
