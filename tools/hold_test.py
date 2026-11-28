#!/usr/bin/env python3
"""Press/hold timing test for the VSDinside N1 (USB 5548:1002).

Answers: which release states each control reports (0 vs 2 on extra button
0x1e), and how that depends on how long the control is held.

Put the device in SOFTWARE mode first. Sends only CRT DIS, CRT CONNECT and a
CONNECT keepalive every 8 s. Results go to captures/hold_test.json.
"""
import json
import pathlib
import sys
import threading
import time

import hid

VID, PID = 0x5548, 0x1002
ACK = bytes([0x41, 0x43, 0x4B, 0x00, 0x00, 0x4F, 0x4B, 0x00])


def packet(cmd):
    body = b"CRT\x00\x00" + cmd
    return b"\x00" + body + bytes(1024 - len(body))


def main():
    info = next((d for d in hid.enumerate(VID, PID) if d["usage_page"] == 0xFFA0), None)
    if info is None:
        sys.exit("Vendor interface not found.")
    dev = hid.device()
    dev.open_path(info["path"])
    lock = threading.Lock()
    stop = threading.Event()

    def send(cmd):
        with lock:
            dev.write(packet(cmd))

    def keepalive():
        while not stop.wait(8):
            try:
                send(b"CONNECT")
            except OSError:
                pass

    send(b"DIS")
    send(b"CONNECT")
    threading.Thread(target=keepalive, daemon=True).start()

    def collect(seconds):
        """Log every event for `seconds`, with time since the matching press."""
        events, down_at = [], {}
        end = time.monotonic() + seconds
        while (left := end - time.monotonic()) > 0:
            print(f"\r    {left:4.1f} s left ", end="", flush=True)
            data = dev.read(512, timeout_ms=100)
            if not data or bytes(data[:8]) != ACK:
                continue
            now = time.monotonic()
            kid, state = data[9], data[10]
            held = None
            if state == 1:
                down_at[kid] = now
            elif kid in down_at:
                held = round(now - down_at.pop(kid), 3)
            events.append({"id": kid, "state": state, "held_s": held})
            extra = f"  after {held:.3f} s" if held is not None else ""
            print(f"\r    id 0x{kid:02x} state {state}{extra}          ", flush=True)
        print("\r" + " " * 30)
        return events

    tests = [
        ("extra1_taps", 12, "Extra button 1 (top-left, above key 1): 4 QUICK taps."),
        ("extra1_holds", 15, "Extra button 1: hold ~1 s, release, hold ~3 s, release."),
        ("extra2_taps", 12, "Extra button 2 (above key 2): 4 QUICK taps."),
        ("extra2_holds", 15, "Extra button 2: hold ~1 s, release, hold ~3 s, release."),
        ("knob_taps", 12, "Knob: 4 QUICK presses."),
        ("knob_holds", 15, "Knob: hold ~1 s, release, hold ~3 s, release."),
        ("key1_taps", 12, "LCD key 1 (top-left): 4 QUICK taps."),
        ("key1_holds", 15, "LCD key 1: hold ~1 s, release, hold ~5 s, release."),
        ("two_keys", 15, "Hold LCD key 1, and while holding it tap LCD key 3, then release key 1."),
    ]
    results = {}
    for n, (name, secs, prompt) in enumerate(tests, 1):
        print(f"TEST {n}/{len(tests)}  {prompt}")
        for i in range(3, 0, -1):
            print(f"\r    get ready... {i}", end="", flush=True)
            time.sleep(1)
        print("\r    GO                ")
        results[name] = collect(secs)

    stop.set()
    out = pathlib.Path(__file__).resolve().parent.parent / "captures" / "hold_test.json"
    out.write_text(json.dumps(results, indent=2))
    dev.close()
    print(f"Saved to {out}")


if __name__ == "__main__":
    main()
