#!/usr/bin/env python3
"""Guided input mapping for the VSDinside N1 (USB 5548:1002).

Put the device in SOFTWARE mode first (knob press-and-turn: keyboard ->
calculator -> software). The script then sends only the commands already
verified on this unit: CRT DIS, CRT CONNECT, and CRT CONNECT every 8 s as a
keepalive (the device drops off USB ~35 s after the last command otherwise).

It prompts for one control at a time and records the raw event ids to
captures/input_map.json.
"""
import json
import pathlib
import sys
import threading
import time

import hid

VID, PID = 0x5548, 0x1002
PREFIX = b"CRT\x00\x00"
ACK = bytes([0x41, 0x43, 0x4B, 0x00, 0x00, 0x4F, 0x4B, 0x00])


def packet(cmd):
    body = PREFIX + cmd
    return b"\x00" + body + bytes(1024 - len(body))


class Deck:
    def __init__(self):
        info = next((d for d in hid.enumerate(VID, PID) if d["usage_page"] == 0xFFA0), None)
        if info is None:
            sys.exit("Vendor interface not found. Is the USB switch on this computer?")
        self.dev = hid.device()
        self.dev.open_path(info["path"])
        self.lock = threading.Lock()
        self.stop = threading.Event()

    def send(self, cmd):
        with self.lock:
            self.dev.write(packet(cmd))

    def keepalive(self):
        while not self.stop.wait(8):
            try:
                self.send(b"CONNECT")
            except OSError:
                pass

    def event(self, timeout):
        """Return (id, state) for the next ACK report, or None on timeout."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            data = self.dev.read(512, timeout_ms=100)
            if data and bytes(data[:8]) == ACK:
                return data[9], data[10]
        return None

    def drain(self, quiet=0.6):
        """Collect events until `quiet` seconds pass with none."""
        out = []
        while (e := self.event(quiet)) is not None:
            out.append(e)
        return out


def fmt(events):
    return " ".join(f"{i:02x}/{s}" for i, s in events) or "(none)"


def main():
    deck = Deck()
    deck.send(b"DIS")
    deck.send(b"CONNECT")
    threading.Thread(target=deck.keepalive, daemon=True).start()
    deck.drain(0.3)

    result = {"lcd_keys": [], "steps": {}}
    print("\nConnected. Events are shown as id/state (1 = down, 0 = up).\n")

    # LCD keys: reading order until the first key comes back.
    print("STEP 1  LCD keys")
    print("  Press each LCD key ONCE, top-left first, then left to right, row by row.")
    print("  When you've done them all, press the TOP-LEFT key again to finish.\n")
    first = None
    while True:
        e = deck.event(120)
        if e is None:
            print("  (timed out)")
            break
        kid, state = e
        if state != 1:
            continue
        if first is None:
            first = kid
        elif kid == first:
            print("  done.\n")
            deck.drain()
            break
        n = len(result["lcd_keys"]) + 1
        result["lcd_keys"].append(kid)
        print(f"  key #{n:<2} -> id 0x{kid:02x}")

    steps = [
        ("extra_1", "Press the FIRST extra (non-LCD) button once. Describe where it is afterwards."),
        ("extra_2", "Press the SECOND extra button once (or wait 20 s if there isn't one)."),
        ("extra_3", "Press a THIRD extra button once (or wait 20 s if there isn't one)."),
        ("knob_press", "Press the knob once (quick tap) and release."),
        ("knob_hold", "Press and HOLD the knob for about 3 seconds, then release."),
        ("knob_cw", "Turn the knob CLOCKWISE exactly ONE click."),
        ("knob_ccw", "Turn the knob ANTI-CLOCKWISE exactly ONE click."),
        ("knob_cw_fast", "Turn the knob CLOCKWISE quickly, about 5 clicks."),
        ("key_hold", "Press and HOLD the top-left LCD key for about 3 seconds, then release."),
    ]
    for n, (name, prompt) in enumerate(steps, start=2):
        print(f"STEP {n}  {prompt}")
        e = deck.event(20)
        if e is None:
            print("  nothing received, skipped.\n")
            result["steps"][name] = []
            continue
        t0 = time.monotonic()
        events = [e] + deck.drain(1.0 if "hold" not in name else 4.0)
        result["steps"][name] = [{"id": i, "state": s} for i, s in events]
        print(f"  got: {fmt(events)}  ({time.monotonic() - t0:.1f}s)\n")

    deck.stop.set()
    out = pathlib.Path(__file__).resolve().parent.parent / "captures" / "input_map.json"
    result["lcd_keys"] = [f"0x{k:02x}" for k in result["lcd_keys"]]
    out.write_text(json.dumps(result, indent=2))
    print(f"Saved to {out}")
    print("Keepalive stopped; the device will reset itself in about 35 s.")


if __name__ == "__main__":
    main()
