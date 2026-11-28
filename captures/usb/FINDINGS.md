# VSD Craft capture findings (2026-10-27)

VSD Craft 3.10.205.0918 on Windows, kept offline by firewall rules. Device firmware shown by
VSD Craft: `V3.VSD N1.02.016`. Captured with USBPcap and decoded with
`tools/decode_pcap.py`. The raw captures aren't published (they contain VSD
Craft's bundled artwork); this file is the summary.

Transport recap: OUT endpoint 0x03 (1024-byte reports), IN endpoint 0x82 (512-byte reports).

## Startup (S1, and again at the S2 relaunch: identical)

| t (ms) | Command | Payload after the name |
|---|---|---|
| 0 | `DIS` | |
| 0 | `LIG` | `00 00 19` (25 %) |
| 1 | `QUCMD` | `1f 11 00 11 00 11` |
| 37 | `LIG` | `00 00 19` |
| 49 | `BAT` → target 0x12 | one 80×80 JPEG, then `STP` |
| 53 | `CLE` ×2 | `00 00 00 ff` |
| 69 | images | all 18 targets (keys 96×96, strip 80×80) |
| 167 | `MOD` | `00 00 33` (software mode) |
| 168 | IN | `ACK\0\0OK\0\0` `aa ff` (only non-event reply seen; follows QUCMD/MOD) |
| … | `CLE ff` ×2 + full image refresh, repeated a few times | |

Then: `CONNECT` every **10.000 s** (min 9.993, max 10.007) for the whole session.

## Shutdown (tray → Exit)

`CLE 00 00 44 43` (`"DC"` in place of a key id), then `HAN`. Nothing after that.

## Image traffic

- Keys 1–15 (0x01–0x0f): 96×96 JPEG. Strip slots 16–18 (0x10–0x12): **80×80** JPEG.
- VSD Craft re-sends images continuously, about 25 per second per slot even when static
  (≈112 MB/min of USB traffic). Our daemon only needs to send on change.
- Each upload is `BAT` + data pages + `STP` (commit per image).

## Strip screen (S2)

- The three strip slots are the **labels of the top-row controls**: in the editor, slot 16
  belongs to extra button 1, slot 17 to extra button 2, slot 18 to the knob (it shows the knob
  action, e.g. a brightness gauge with the current %).
- VSD Craft has no "whole strip" or background feature. "GIF Wallpaper" is a profile of
  animated per-key images.
- The panel behind keys and strip is a single **480×854** LCD: the only full-screen image is
  "Replace the boot logo (Resolution 480*854)", which writes to flash. Not exercised.

## Brightness (S3)

Slider drags send `LIG 00 00 <pct>` every ~30 ms while moving: values seen 0x3b, 0x52, 0x60,
0x64 (100), 0x40, 0x26, 0x12, 0x06, **0x00** (0 %), 0x23, 0x30, 0x32 (50). Linear percent,
0–100, no other command.

## Rotation (S5)

Settings → Device → Rotate (Default / 90° / 180° / 270°). Choosing 180° sent `CLE ff` ×2 and a
full image refresh with the **images rotated by the host** (key 15's ">" arrived as "<", strip
16's "^" as "v"). No rotation command goes to the device.

## Automatic screen off (S5)

Set to 1 minute. After 60 s of host idle VSD Craft sent **`HAN`** and stopped sending images;
`CONNECT` keepalives continued. On the next host activity it sent **`DIS`** and resumed images
(no other re-init). So `HAN` = screen off / sleep, `DIS` = wake (and the first command of init).

## Open

- `QUCMD 1f 11 00 11 00 11` meaning, and whether the `aa ff` reply belongs to it or to `MOD`.
- Whether strip slots accept 96×96 as well as 80×80 (our earlier 96×96 test displayed with all
  four edges visible, so the slot may scale or crop).
