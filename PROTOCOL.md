# VSDinside Stream Controller N1 — USB protocol

Community notes on the USB protocol of the **VSDinside N1** stream controller, written while
building an open, cross-platform replacement for the vendor app (VSD Craft).

Everything here was checked against one real device (details below) by sending commands with
`hidapi` and by recording VSD Craft's own traffic with USBPcap. Each fact is marked:

- **Verified**: we sent it ourselves and saw the result on the device.
- **Observed**: seen in VSD Craft's traffic, not yet reproduced by us.
- **Unknown**: open question.

> **Which "N1"?** Several unrelated products are sold as "N1". This document covers
> **USB VID `0x5548`, PID `0x1002`** only. Other projects describe devices with ids such as
> `6603:1000` or `6603:1007`; their layouts and commands may differ, so don't assume they match.

## Test device

| | |
|---|---|
| USB id | `5548:1002` |
| Product string | `HOTSPOTEKUSB HID DEMO` |
| Firmware (as shown by VSD Craft) | `V3.VSD N1.02.016` |
| Reference app | VSD Craft 3.10.205 (Windows) |

## 1. USB interfaces

The device is a composite HID device with two interfaces.

| Interface | Usage | Reports | Purpose |
|---|---|---|---|
| MI_00 | vendor page `0xFFA0`, usage `0x01` | input **512** bytes, output **1024** bytes, **no report IDs** | the protocol in this document |
| MI_01 | boot keyboard (report ID 1) + Consumer Control (report ID 2) | | used in the built-in "keyboard" mode |

Endpoints seen in captures: OUT `0x03` (1024-byte transfers) and IN `0x82` (512-byte transfers).

With `hidapi`, writes to MI_00 are **1025 bytes**: a leading `0x00` (no report ID) followed by the
1024-byte report. Reads return 512 bytes. *(Verified)*

On Windows the keyboard collection of MI_01 can't be opened for reading (the OS owns it). That
doesn't matter: in software mode every control is reported on MI_00.

## 2. Physical layout and ids

Portrait orientation, 3 columns × 5 rows of LCD keys, with a top row of controls and a strip
screen between the top row and the keys:

```
 [extra1 0x1e] [extra2 0x1f]   (knob 0x23 / 0x32 / 0x33)
 [ strip 0x10 ][ strip 0x11 ][ strip 0x12 ]    <- strip screen, 3 image slots
 [ key 0x01 ][ key 0x02 ][ key 0x03 ]
 [ key 0x04 ][ key 0x05 ][ key 0x06 ]
 [ key 0x07 ][ key 0x08 ][ key 0x09 ]
 [ key 0x0a ][ key 0x0b ][ key 0x0c ]
 [ key 0x0d ][ key 0x0e ][ key 0x0f ]
```

| Id | Control | Input event | Image target |
|---|---|---|---|
| `0x01`–`0x0f` | LCD keys, reading order | press / release | 96×96 |
| `0x10`, `0x11`, `0x12` | strip slots, left to right | — | 80×80 (VSD Craft) |
| `0x1e` | extra button 1 (above key 1) | press / release | — |
| `0x1f` | extra button 2 (above key 2) | press / release | — |
| `0x23` | knob press | press / release | — |
| `0x32` | knob turned anticlockwise (one detent) | one event | — |
| `0x33` | knob turned clockwise (one detent) | one event | — |

For the LCD keys, the image target id equals the input event id. *(Verified)*

In VSD Craft's editor, the three strip slots are the **labels for the top-row controls**: slot
`0x10` belongs to extra button 1, `0x11` to extra button 2 and `0x12` to the knob. The firmware
doesn't link them; they're just three images. *(Observed)*

The whole display behind the keys and the strip is a single **480×854** LCD. VSD Craft's only
full-screen image is "Replace the boot logo (480*854)", which presumably writes to flash; we
haven't used it. Images can't be drawn into the gaps between strip slots with `BAT`. *(Observed
/ Verified)*

## 3. Modes

The device has three modes. A **press-and-turn of the knob** cycles them in this order *(Verified)*:

1. **Keyboard** (power-on default): keys act as a fixed keyboard (arrows, Home, End, PgUp…) via MI_01.
2. **Calculator**: the keys become a calculator; the strip shows as one continuous display.
3. **Software**: the host draws all images and receives all input on MI_00.

Changing mode does **not** re-enumerate USB. Input events on MI_00 are only sent in **software
mode, after `DIS` + `CONNECT`** (§5). A host can switch to software mode itself with `MOD 3` (§4),
sent from any mode. *(Verified)*

## 4. Output commands (host → device)

Every command is one 1024-byte output report:

```
43 52 54 00 00  <command name, ASCII>  <payload>  00 00 ... (zero-padded to 1024)
 C  R  T \0 \0
```

The device never acknowledges commands; there's no reply to wait for (except the single report
in §5.3).

| Command | Bytes after `CRT\0\0` | Meaning | Status |
|---|---|---|---|
| `DIS` | `44 49 53` | start of a session; also **wakes the screen** after `HAN` | Verified |
| `CONNECT` | `43 4f 4e 4e 45 43 54` | session start / **keepalive** (§6) | Verified |
| `LIG` | `4c 49 47 00 00 <pct>` | brightness, `pct` = 0–100 (`0x00`–`0x64`), linear | Verified |
| `MOD` | `4d 4f 44 00 00 <'1'/'2'/'3'>` | mode: `0x31` keyboard, `0x32` calculator, `0x33` software | `0x33` verified |
| `CLE` | `43 4c 45 00 00 00 <id>` | clear one image target; `id = 0xff` clears all | Verified (`0xff`) |
| `CLE` "DC" | `43 4c 45 00 00 44 43` | sent by VSD Craft on exit, before `HAN` | Observed |
| `STP` | `53 54 50` | commit: shows what was sent since the last `STP` | Verified |
| `HAN` | `48 41 4e` | **screen off** (sleep); `DIS` wakes it | Observed |
| `BAT` | `42 41 54 00 00 <len_hi> <len_lo> <id>` + data pages | upload one image (§4.1) | Verified |
| `QUCMD` | `51 55 43 4d 44 1f 11 00 11 00 11` | sent once at VSD Craft startup; meaning unknown | Unknown |

Commands we have deliberately **not** sent, and that other projects describe for related
devices: `LOG` (boot logo, likely writes flash) and anything firmware-related (an `APPNEW`
command is reported to reboot related devices into firmware-update mode). Don't send unknown
commands to a device you care about.

### 4.1 Images (`BAT`)

1. Send `BAT` with the JPEG length as a big-endian 16-bit value and the target id. The two bytes
   before the length have always been `00 00`, so this may really be a 32-bit length.
   Example: `43 52 54 00 00 42 41 54 00 00 12 77 12` = 0x1277 (4727) bytes for target `0x12`.
2. Send the raw JPEG bytes in **1024-byte pages**, each a plain output report with no header;
   zero-pad the last page.
3. Send `STP` to display it. VSD Craft commits after every image. *(Verified: one image per
   `STP`; batching several images before one `STP` is untested.)*

Image format *(Verified)*:

- Baseline JPEG; we used Pillow at quality 90 with no trouble.
- Keys: **96×96**. The image fills the key exactly; it is drawn upright and unmirrored in the
  portrait orientation above. A smaller image is drawn at the top-left (64×64 fills ⅔ of the key).
- Strip slots: VSD Craft sends **80×80**. A 96×96 test image also displayed with all four edges
  visible, so the slot may scale or crop; 80×80 is the safe choice.
- **Rotation** (VSD Craft setting 90°/180°/270°) is done by the host, which rotates the
  images before sending; there is no rotation command. *(Observed)*

## 5. Input reports (device → host)

### 5.1 Events

512-byte input report on MI_00:

```
offset: 0  1  2  3  4  5  6  7  8   9     10
        41 43 4b 00 00 4f 4b 00 00  <id>  <state>   00 ...
         A  C  K \0 \0  O  K \0 \0
```

- `id`: control id from §2.
- `state`: `1` = pressed, `0` = released. Knob turns (`0x32`, `0x33`) arrive as a single report
  with state `0`, one per detent.
- Extra button `0x1e` has occasionally reported its release as state **`2`** (seen 3 times, so
  far only on the first release of a fresh session). **Treat any state other than 1 as a release.**

*(Verified)*

### 5.2 Input behaviour

- Every control reports press and release separately, however long it's held; there is no
  long-press event, so hold detection is the host's job.
- **No rollover**: a key pressed while another is held is not reported.

*(Verified)*

### 5.3 Other replies

The only non-event report seen: `41 43 4b 00 00 4f 4b 00 00 aa ff`, arriving about 130 ms after
`QUCMD` (just after `MOD 3`) during VSD Craft's startup. Which command it answers is unknown.
*(Observed)*

## 6. Session lifecycle

### 6.1 Watchdog

After the host's **last command**, the device drops off USB at **35.0 s**, re-enumerates about
3.8 s later, and comes back in **keyboard mode** with images gone. Any regular command prevents
this: `CONNECT` every 8 s held a session for minutes in our tests; VSD Craft sends `CONNECT`
every **10.0 s**. *(Verified)*

A write that fails (hidapi returns -1) or a read error means the device has gone (watchdog, a
USB switch, unplugged). Treat it as a disconnect: reopen when the device reappears and re-run
the full init. *(Verified)*

### 6.2 Minimal init (what we use)

```
MOD 3            -> software mode (needed after power-on or a watchdog reset)
DIS
CONNECT          -> events start arriving
LIG <pct>
CLE ff, STP      -> optional: clear old images
BAT ... STP      -> once per image (18 targets)
CONNECT every 8-10 s
```

*(Verified)*

### 6.3 VSD Craft's sequence, for reference

Startup (identical on every launch), times from the first command:

| ms | Command |
|---|---|
| 0 | `DIS` |
| 0 | `LIG 25` |
| 1 | `QUCMD 1f 11 00 11 00 11` |
| 37 | `LIG 25` |
| 49 | `BAT` → `0x12`, `STP` |
| 53 | `CLE ff` ×2 |
| 69 | all 18 images |
| 167 | `MOD 3` |
| … | `CLE ff` ×2 + a full image refresh, a few times |

Then `CONNECT` every 10 s. VSD Craft also re-sends every image about 25 times per second
continuously, even when nothing changes (≈112 MB/min of USB traffic); this isn't required.

- **Screen off** (setting "Automatic screen off"): after the idle time, `HAN`; images stop,
  `CONNECT` keepalives continue. On host activity: `DIS`, then images resume.
- **Exit**: `CLE 00 00 44 43` ("DC"), then `HAN`.

*(Observed)*

## 7. Open questions

- What `QUCMD 1f 11 00 11 00 11` does, and whether the `aa ff` reply answers it or `MOD`.
- Whether strip slots take 96×96 natively or scale; what `CLE "DC"` clears beyond `CLE ff`.
- Whether several `BAT` uploads can share one `STP`.
- The exact meaning of `DIS` (it starts sessions and wakes the screen) and of `MOD 1`/`MOD 2`.
- The state `2` release on `0x1e`.

## 8. Related work

These projects document related devices and helped guide where to look. Facts above were
re-checked on this device rather than copied:

- [mirajazz](https://github.com/4ndv/mirajazz): Rust library for Mirabox/Ajazz-family devices.
- [streamdock-m18](https://github.com/bidoofgoo/streamdock-m18): protocol notes for the M18
  (`5548:1000`).
- [streamdock](https://github.com/stevemurr/streamdock): another Stream Dock library.
- [opendeck-vsd-n1](https://github.com/forgesoftware-fs/opendeck-vsd-n1): OpenDeck plugin for
  the same `5548:1002`, with French protocol notes from usbmon captures.

## 9. Reproducing

The scripts in `tools/` are the evidence for the claims marked **Verified**:

- `probe_n1.py`: read-only HID descriptor dump.
- `listen_n1.py`: passive listener.
- `send_n1.py`: command sender (dry-run unless `--send`).
- `map_n1.py`, `hold_test.py`: input mapping and timing tests.
- `decode_pcap.py`: decodes USBPcap captures of the N1.

The USB captures of VSD Craft aren't published: they contain VSD Craft's bundled artwork. The
byte sequences quoted above are taken from them, and `decode_pcap.py` reproduces the analysis
from a capture of your own.
