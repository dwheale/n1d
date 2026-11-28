# n1d

An open, lightweight driver for the **VSDinside N1** stream controller (USB `5548:1002`), for
Windows and macOS. It replaces the vendor app (VSD Craft): no account, no network access, no
background image streaming; a single small binary.

- Draws your own labels, colours and pictures on the 15 keys and the 3 strip slots.
- Runs actions on key, button and knob events: key combinations, media keys, typing text,
  starting programs, opening URLs or files, and device brightness.
- Separate layouts per machine (matched on hostname and/or OS), from one config file.
- Survives USB switches and replugging: when the device comes back it is re-initialised and
  redrawn automatically. Config changes are picked up while it runs.

The protocol is documented in [PROTOCOL.md](PROTOCOL.md).

> Several unrelated products are sold as "N1". This works with USB id `5548:1002` only.

## Install

Download the archive for your system from the
[releases page](../../releases): `n1d-windows-x86_64.zip` or `n1d-macos-aarch64.tar.gz`
(Apple Silicon). VSD Craft must not be running at the same time.

1. Put `n1d` where it will live, for example `%LOCALAPPDATA%\Programs\n1d\` on Windows or
   `~/Applications/n1d/` on macOS.
2. From a terminal in that folder run `n1d install`. This makes n1d start at login (per user,
   no admin rights) and starts it now.

n1d runs in the background with a tray icon (Windows) or menu-bar icon (macOS). Its menu shows
whether the N1 is connected and which layout is active, and has **Edit config**, **Reload
config**, **Show log**, **Start at login** and **Quit**.

`n1d uninstall` stops it starting at login. Running `n1d` by hand works too; only one copy runs
at a time.

| | Windows | macOS |
|---|---|---|
| Config | `%APPDATA%\n1d\config.toml` | `~/Library/Application Support/n1d/config.toml` |
| Log | `%LOCALAPPDATA%\n1d\n1d.log` | `~/Library/Logs/n1d.log` |
| Start at login | `HKCU\…\CurrentVersion\Run` value `n1d` | LaunchAgent `~/Library/LaunchAgents/io.github.dwheale.n1d.plist` |

A starter config is written on first start. Options:

```
n1d [--config PATH] [--foreground] [--no-tray]
n1d install [--config PATH]
n1d uninstall
```

`--foreground` shows the live log in a console window instead of the log file.

### macOS notes

- The binary isn't notarised. If macOS blocks it, run
  `xattr -d com.apple.quarantine ./n1d` once.
- Key and media-key actions need **Accessibility** permission (System Settings → Privacy &
  Security → Accessibility). macOS asks the first time an action sends a key.

## Configure

See [examples/config.toml](examples/config.toml); every option is described there. In short:

```toml
brightness = 60

[[layout]]
name = "work"
hostname = "WORK-PC"     # optional
os = "windows"           # optional: windows or macos

[layout.controls.key1]
label = "Mute"
color = "#7a1f1f"
action = { type = "media", key = "mute" }

[layout.controls.knob_right]
action = { type = "media", key = "volume_up" }
```

Layouts are tried in order and the first match wins; a layout without `hostname`/`os` matches
any machine.

Set `RUST_LOG=debug` for a more detailed log.

## Build from source

Requires a stable Rust toolchain (on Windows, with the MSVC build tools).

```
cargo build --release
```

CI builds and tests every push on Windows and macOS; pushing a `v*` tag publishes release
binaries.

## Repository layout

- `src/`: the daemon. `protocol.rs` is the byte-level protocol, with unit tests.
- `PROTOCOL.md`: protocol documentation.
- `tools/`: the Python scripts used to work out the protocol (probe, listener, sender, input
  mapping, USB capture decoder). They need `hidapi` and `Pillow`.
- `captures/`: results of those experiments.

## Licence

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT licence](LICENSE-MIT) at your option.

Not affiliated with VSDinside or MiraBox.
