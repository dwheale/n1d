//! Per-OS plumbing: where logs go, console handling on Windows, and the single-instance lock.

use std::fs::{File, OpenOptions};
use std::path::PathBuf;

use anyhow::{Context, Result};

/// Keep the log under this size; the previous one is kept as `n1d.old.log`.
const MAX_LOG: u64 = 1024 * 1024;

fn data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("n1d")
}

pub fn log_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Some(home) = dirs::home_dir() {
        return home.join("Library/Logs/n1d.log");
    }
    data_dir().join("n1d.log")
}

/// Log to the console (`foreground`) or to the log file.
pub fn init_logging(foreground: bool) -> Result<()> {
    let mut builder =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"));
    if !foreground {
        let path = log_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG) {
            let _ = std::fs::rename(&path, path.with_file_name("n1d.old.log"));
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .with_context(|| format!("opening {}", path.display()))?;
        builder.target(env_logger::Target::Pipe(Box::new(file)));
    }
    builder.init();
    Ok(())
}

/// Take the single-instance lock. `Ok(None)` means another n1d already holds it.
/// Keep the returned file open for as long as the process runs.
pub fn instance_lock() -> Result<Option<File>> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let path = dir.join("n1d.lock");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => {
            Err(e).with_context(|| format!("locking {}", path.display()))
        }
    }
}

/// The release binary has no console on Windows. Command-line uses (`--help`, `install`) attach
/// to the terminal they were started from so their output shows up there.
pub fn attach_parent_console() {
    #[cfg(windows)]
    // SAFETY: plain Win32 call; failure (no parent console) is harmless.
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

/// `--foreground` on Windows opens a console window of its own for the live log.
pub fn open_console() {
    #[cfg(windows)]
    // SAFETY: plain Win32 call; failure (already has a console) is harmless.
    unsafe {
        windows_sys::Win32::System::Console::AllocConsole();
    }
}

/// Open a text file in the user's editor.
pub fn edit_file(path: &std::path::Path) -> Result<()> {
    #[cfg(windows)]
    let child = std::process::Command::new("notepad.exe").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let child = std::process::Command::new("open")
        .arg("-t")
        .arg(path)
        .spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let child = std::process::Command::new("xdg-open").arg(path).spawn();
    child.with_context(|| format!("opening {}", path.display()))?;
    Ok(())
}
