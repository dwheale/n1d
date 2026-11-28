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
(Apple Silicon). Unpack it and run `n1d`. VSD Craft must not be running at the same time.

On first start n1d writes a starter config and prints its location:

| OS | Config file |
|---|---|
| Windows | `%APPDATA%\n1d\config.toml` |
| macOS | `~/Library/Application Support/n1d/config.toml` |

Use `n1d --config PATH` to use another file.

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

Logging goes to the console; set `RUST_LOG=debug` for more detail.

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
