//! Start at login, per user, no admin rights needed.
//!
//! - Windows: a value in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//! - macOS: a LaunchAgent in `~/Library/LaunchAgents`, restarted by launchd if it crashes (but
//!   not after Quit, which exits cleanly).

use std::path::Path;

use anyhow::{Context, Result};

/// The command line that starts n1d: this binary, plus `--config` when one was given.
fn command_line(config: Option<&Path>) -> Result<Vec<String>> {
    let exe = std::env::current_exe().context("finding the n1d binary")?;
    let mut args = vec![exe.to_string_lossy().into_owned()];
    if let Some(cfg) = config {
        let cfg = std::fs::canonicalize(cfg).unwrap_or_else(|_| cfg.to_path_buf());
        args.push("--config".into());
        args.push(cfg.to_string_lossy().into_owned());
    }
    Ok(args)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use anyhow::bail;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    };

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE: &str = "n1d";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn enable(config: Option<&Path>) -> Result<()> {
        let cmd = command_line(config)?
            .iter()
            .map(|a| format!("\"{a}\""))
            .collect::<Vec<_>>()
            .join(" ");
        let data = wide(&cmd);
        let (key, value) = (wide(RUN_KEY), wide(VALUE));
        // SAFETY: all pointers are valid NUL-terminated UTF-16 buffers for the call's duration.
        let rc = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        };
        if rc != ERROR_SUCCESS {
            bail!("writing the Run registry value failed (error {rc})");
        }
        Ok(())
    }

    pub fn disable() -> Result<()> {
        let (key, value) = (wide(RUN_KEY), wide(VALUE));
        // SAFETY: as above.
        let rc = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) };
        if rc != ERROR_SUCCESS && rc != ERROR_FILE_NOT_FOUND {
            bail!("removing the Run registry value failed (error {rc})");
        }
        Ok(())
    }

    pub fn is_enabled() -> bool {
        let (key, value) = (wide(RUN_KEY), wide(VALUE));
        // SAFETY: a null data pointer asks only whether the value exists.
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        rc == ERROR_SUCCESS
    }

    /// Windows doesn't start Run entries until the next login, so start one now.
    pub fn start_now(config: Option<&Path>) -> Result<()> {
        use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
        use windows_sys::Win32::System::Console::{
            GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        };
        let args = command_line(config)?;
        // A child inherits every inheritable handle, not just its stdio. If our output is a
        // pipe (e.g. `n1d install | more`), n1d would hold it open and the pipe would never
        // close, so stop our own std handles from being inherited first.
        for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // SAFETY: plain Win32 calls on our own std handles; failure is harmless.
            unsafe {
                SetHandleInformation(GetStdHandle(id), HANDLE_FLAG_INHERIT, 0);
            }
        }
        std::process::Command::new(&args[0])
            .args(&args[1..])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .context("starting n1d")?;
        Ok(())
    }

    pub fn stop_now() {}
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    const LABEL: &str = "io.github.dwheale.n1d";

    fn plist_path() -> Result<PathBuf> {
        let home = dirs::home_dir().context("finding the home folder")?;
        Ok(home
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist")))
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn domain() -> Result<String> {
        let out = Command::new("id")
            .arg("-u")
            .output()
            .context("running id -u")?;
        Ok(format!(
            "gui/{}",
            String::from_utf8_lossy(&out.stdout).trim()
        ))
    }

    pub fn enable(config: Option<&Path>) -> Result<()> {
        let args: String = command_line(config)?
            .iter()
            .map(|a| format!("        <string>{}</string>\n", xml_escape(a)))
            .collect();
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>
{args}    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <dict>
        <key>SuccessfulExit</key>
        <false/>
    </dict>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#
        );
        let path = plist_path()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, plist).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }

    pub fn disable() -> Result<()> {
        let path = plist_path()?;
        if path.exists() {
            std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        }
        Ok(())
    }

    pub fn is_enabled() -> bool {
        plist_path().is_ok_and(|p| p.exists())
    }

    /// Load the agent now; launchd starts n1d (RunAtLoad).
    pub fn start_now(_config: Option<&Path>) -> Result<()> {
        let path = plist_path()?;
        let status = Command::new("launchctl")
            .arg("bootstrap")
            .arg(domain()?)
            .arg(&path)
            .status()
            .context("running launchctl")?;
        if !status.success() {
            log::warn!("launchctl bootstrap failed (already loaded?)");
        }
        Ok(())
    }

    /// Unload the agent, which also stops an n1d that launchd started.
    pub fn stop_now() {
        if let Ok(domain) = domain() {
            let _ = Command::new("launchctl")
                .arg("bootout")
                .arg(format!("{domain}/{LABEL}"))
                .status();
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::*;
    use anyhow::bail;

    pub fn enable(_config: Option<&Path>) -> Result<()> {
        bail!("start at login is only supported on Windows and macOS")
    }
    pub fn disable() -> Result<()> {
        Ok(())
    }
    pub fn is_enabled() -> bool {
        false
    }
    pub fn start_now(_config: Option<&Path>) -> Result<()> {
        Ok(())
    }
    pub fn stop_now() {}
}

pub use imp::{disable, enable, is_enabled, start_now, stop_now};
