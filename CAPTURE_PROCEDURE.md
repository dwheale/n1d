# USB capture of VSD Craft driving the N1 (task 4)

Goal: record what VSD Craft sends to the N1 so we can answer the open questions:

1. Is there a command that draws across the whole strip screen, including the gaps between slots 16-18?
2. What does `QUCMD 1f 11` do, and what comes back?
3. What are VSD Craft's 80×80 JPEGs for?
4. What does VSD Craft send on start-up, as a keepalive, and when it closes?

Nothing here is installed or run until you say yes to each part.

---

## Part 0: Safety rules for the whole session

- **Never accept a firmware update in VSD Craft.** The M18 project found that the updater
  reboots the device into a flashing mode (`APPNEW`). If VSD Craft offers an update, close the
  prompt.
- **Keep VSD Craft offline** (see Part 2) so it can't send telemetry or fetch updates.
- **Stop our own scripts first.** Only VSD Craft should be talking to the device during a capture.
- A capture records **every** USB device on the same controller, including the keyboard and
  mouse. The raw `.pcapng` files stay in `captures/usb/` and are not shared. Only filtered
  extracts of N1 traffic go into PROTOCOL.md.

## Part 1: Install Wireshark with USBPcap (needs your yes)

| | |
|---|---|
| What | Wireshark (packet analyser) plus USBPcap (a USB capture filter driver), from the single official installer |
| Source | https://www.wireshark.org/download.html, "Windows x64 Installer" |
| System changes | installs a **kernel filter driver** (USBPcap) on the USB root hubs; needs admin and usually a **reboot** |
| Why | USBPcap is the standard way to see USB traffic on Windows; `tshark` (included) lets me decode the captures with a script |
| Undo | uninstall "USBPcap" and "Wireshark" from Settings > Apps, then reboot |

Steps (you do these):

1. Download the installer from the official page above.
2. Run it. On the **Components** page, keep the defaults. When asked, **tick "Install USBPcap"**.
   Npcap is offered too; it is only needed for network capture, so you can untick it.
3. Reboot when prompted. Without a reboot, USBPcap usually can't see devices that were already
   plugged in.

Check (I can run this once you've installed it; it only lists interfaces):
`"C:\Program Files\Wireshark\tshark.exe" -D` should list `USBPcap1`, `USBPcap2`, ...

## Part 2: Install VSD Craft, offline (needs your yes)

| | |
|---|---|
| What | the vendor app, used only as a reference during capture |
| Source | the official VSDinside download page (you fetch it; I won't download it) |
| Privacy | it may phone home; it stays offline for the whole session |
| Undo | uninstall from Settings > Apps after the captures; delete its `%APPDATA%` folder if any is left |

Ways to keep it offline (pick one):

- **A. Simplest:** disconnect Wi-Fi/Ethernet while VSD Craft is installed and running, then
  quit it before reconnecting.
- **B. Firewall rule:** block outbound traffic for its exe. This is a persistent system change,
  so I'd give you the exact command and wait for your yes.

Do not let VSD Craft start with Windows (untick any "launch at startup" option), and quit it
fully (tray icon > Exit) after each scenario.

## Part 3: Which USBPcap interface to capture on

The N1 currently sits on the Intel xHCI controller, root hub port 1
(`PCIROOT(0)#PCI(1400)#USBROOT(0)#USB(1)`). After Part 1, I'll run `tshark -D` and
USBPcap's device listing (both read-only) and tell you which `USBPcapN` has the N1 on it.
Keep the N1 in the **same port** for all scenarios.

## Part 4: Scenarios

Capture each scenario as its own file in `captures/usb/`. I'll give you the exact `tshark`
command for each one. It records to a file until you press Ctrl+C. Write down roughly when
you did each action.

| ID | File | What you do | What it answers |
|---|---|---|---|
| S1 | `S1-startup.pcapng` | Start capture, then start VSD Craft, wait 60 s doing nothing, quit VSD Craft fully, wait 40 s, stop | the whole init sequence, `QUCMD` and its reply, keepalive cadence, shutdown commands |
| S2 | `S2-strip.pcapng` | VSD Craft running. Set an image on each of the 3 strip slots, then look for any option that uses the **whole strip** (background / wallpaper / "screen" / "touch bar" / page title) and set it | slot ids, image sizes (80×80?), any whole-strip command |
| S3 | `S3-brightness.pcapng` | Change only the brightness setting in VSD Craft: 100, then 0, then 50, with ~3 s pauses | `LIG` scale, any other brightness commands |
| S4 | `S4-key-image.pcapng` | Change the icon on key 1, then key 15 | confirms the key image path matches ours |
| S5 | `S5-other.pcapng` | Optional: any other feature that looks interesting (screensaver, sleep, page switch, device info / firmware version screen) | whatever's left, e.g. `QUCMD` replies, sleep and wake |

## Part 5: Analysis (me, read-only)

I'll write `tools/decode_pcap.py`. It uses `tshark` to pull the N1's interrupt transfers out of
each capture and prints:

- every `CRT` command with timestamp, direction and payload
- every `ACK` input report
- each JPEG reassembled to `captures/usb/jpeg/` with its target id and pixel size

The results go into PROTOCOL.md.

## Part 6: Clean-up (needs your yes for each)

- Uninstall VSD Craft (and remove the firewall rule, if you chose B).
- Optionally uninstall Wireshark and USBPcap, then reboot.
- Keep or delete the raw `.pcapng` files; the extracts in PROTOCOL.md are all that's needed.
