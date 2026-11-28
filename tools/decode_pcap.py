#!/usr/bin/env python3
"""Decode a USBPcap capture of the VSDinside N1 (USB 5548:1002).

Streams tshark output (no huge temp files) and writes a readable log:
  - every CRT command except image traffic, with time and payload
  - image traffic (BAT + data pages + STP) grouped into bursts per target
  - every input report (ACK events and anything else)
  - each distinct JPEG saved once to <out>/jpeg/, with target id and pixel size

Usage: decode_pcap.py CAPTURE.pcap [--out DIR] [--from SEC] [--to SEC]
--from/--to are seconds relative to the first packet.
"""
import argparse
import collections
import hashlib
import io
import pathlib
import subprocess
import sys

from PIL import Image

TSHARK = r"C:\Program Files\Wireshark\tshark.exe"
PREFIX = b"CRT\x00\x00"
ACK = b"ACK\x00\x00OK\x00"
OUT_EP, IN_EP = "0x03", "0x82"
NAMES = {0x01 + i: f"key{i + 1}" for i in range(15)}
NAMES.update({0x10: "strip16", 0x11: "strip17", 0x12: "strip18", 0x1E: "extra1",
              0x1F: "extra2", 0x23: "knob-press", 0x32: "knob-ccw", 0x33: "knob-cw"})


def packets(path):
    """Yield (t_rel, endpoint, data bytes) for N1 interrupt transfers that carry data."""
    cmd = [TSHARK, "-r", str(path), "-T", "fields", "-E", "separator=|",
           "-e", "frame.time_relative", "-e", "usb.endpoint_address",
           "-e", "usb.transfer_type", "-e", "usb.capdata"]
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          text=True, bufsize=1 << 20) as p:
        for line in p.stdout:
            t, ep, ttype, hexdata = line.rstrip("\n").split("|")
            if ttype != "0x01" or not hexdata:
                continue
            yield float(t), ep, bytes.fromhex(hexdata.replace(":", ""))


def cmd_name(body):
    """Split a CRT body into (ascii command, payload bytes)."""
    n = 0
    while n < len(body) and 0x41 <= body[n] <= 0x5A:
        n += 1
    return body[:n].decode(), body[n:]


def short_hex(b, limit=24):
    b = b.rstrip(b"\x00")
    s = b[:limit].hex(" ")
    return s + (" ..." if len(b) > limit else "")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("capture")
    ap.add_argument("--out")
    ap.add_argument("--from", dest="t_from", type=float, default=0)
    ap.add_argument("--to", dest="t_to", type=float, default=1e12)
    a = ap.parse_args()
    cap = pathlib.Path(a.capture)
    out = pathlib.Path(a.out) if a.out else cap.with_suffix("")
    (out / "jpeg").mkdir(parents=True, exist_ok=True)
    log = open(out / "decoded.txt", "w", encoding="utf-8")

    def emit(t, text):
        log.write(f"{t:10.3f}  {text}\n")

    counts = collections.Counter()
    seen_jpeg = {}                      # sha1 -> filename
    pending = None                      # [key, length, bytearray] while a BAT is in progress
    burst = None                        # dict while consecutive image uploads continue
    last_cmd_t = collections.defaultdict(list)

    def close_burst():
        nonlocal burst
        if burst:
            per = ", ".join(f"{NAMES.get(k, hex(k))}x{n}" for k, n in sorted(burst["keys"].items()))
            sizes = ", ".join(sorted(burst["sizes"]))
            emit(burst["t0"], f"IMAGES  {burst['n']} uploads over {burst['t1'] - burst['t0']:.2f} s"
                 f"  [{per}]  sizes {sizes}  new jpegs {burst['new']}")
            burst = None

    for t, ep, data in packets(cap):
        if t < a.t_from or t > a.t_to:
            continue
        if ep == IN_EP:
            close_burst()
            if data.startswith(ACK):
                kid, state = data[9], data[10]
                emit(t, f"IN   ACK event id 0x{kid:02x} ({NAMES.get(kid, '?')}) state {state}")
                counts["IN ACK event"] += 1
            else:
                emit(t, f"IN   {short_hex(data, 40)}")
                counts["IN other"] += 1
            continue
        if ep != OUT_EP:
            continue

        if pending is not None:          # JPEG data page
            need = pending[1] - len(pending[2])
            pending[2] += data[:need]
            if len(pending[2]) >= pending[1]:
                key, _, jpg = pending
                pending = None
                h = hashlib.sha1(jpg).hexdigest()[:12]
                try:
                    w, hgt = Image.open(io.BytesIO(bytes(jpg))).size
                    size = f"{w}x{hgt}"
                except Exception:
                    size = "bad-jpeg"
                if burst is None:
                    burst = {"t0": t, "n": 0, "keys": collections.Counter(), "sizes": set(), "new": 0}
                burst["t1"] = t
                burst["n"] += 1
                burst["keys"][key] += 1
                burst["sizes"].add(f"{NAMES.get(key, hex(key))}:{size}")
                if h not in seen_jpeg:
                    name = f"{len(seen_jpeg):04d}_t{t:08.2f}_{NAMES.get(key, hex(key))}_{size}_{h}.jpg"
                    (out / "jpeg" / name).write_bytes(jpg)
                    seen_jpeg[h] = name
                    burst["new"] += 1
                counts[f"image to {NAMES.get(key, hex(key))} {size}"] += 1
            continue

        if not data.startswith(PREFIX):
            close_burst()
            emit(t, f"OUT  (not CRT) {short_hex(data)}")
            counts["OUT not CRT"] += 1
            continue

        name, payload = cmd_name(data[len(PREFIX):])
        counts[name] += 1
        last_cmd_t[name].append(t)
        if name == "BAT":
            length = int.from_bytes(payload[2:4], "big")
            pending = [payload[4], length, bytearray()]
            continue
        if name == "STP" and burst is not None:
            continue                     # commit after an image; folded into the burst
        close_burst()
        emit(t, f"OUT  {name:8s} {short_hex(payload)}")

    close_burst()
    log.write("\n== Counts\n")
    for k, v in sorted(counts.items()):
        log.write(f"{v:9d}  {k}\n")
    log.write("\n== Command intervals (s): min / median / max\n")
    for name, ts in sorted(last_cmd_t.items()):
        if len(ts) > 2 and name not in ("BAT", "STP"):
            gaps = sorted(b - x for x, b in zip(ts, ts[1:]))
            log.write(f"  {name:8s} n={len(ts):6d}  {gaps[0]:.3f} / {gaps[len(gaps) // 2]:.3f} / {gaps[-1]:.3f}\n")
    log.close()
    print(f"Wrote {out / 'decoded.txt'} and {len(seen_jpeg)} distinct JPEGs")


if __name__ == "__main__":
    sys.exit(main())
