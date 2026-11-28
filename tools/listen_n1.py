#!/usr/bin/env python3
"""Passive listener for the VSDinside Stream Controller N1 (USB 5548:1002).

Opens every HID collection of the device and prints each input report with a
timestamp. Never writes: no output, feature or init reports are sent, so the
device stays in whatever mode it powered up in.

Each report is also appended as one JSON line to captures/passive_<time>.jsonl
for later analysis.

Usage: python listen_n1.py [--duration SECONDS]
"""
import argparse
import json
import pathlib
import sys
import threading
import time

import hid

VID, PID = 0x5548, 0x1002
READ_SIZE = 1024  # larger than any declared input report (vendor input is 512)


def label_for(d):
    page, usage = d["usage_page"], d["usage"]
    if page >= 0xFF00:
        return f"vendor{d['interface_number']}"
    if page == 0x01 and usage == 0x06:
        return "keyboard"
    if page == 0x0C:
        return "consumer"
    return f"if{d['interface_number']}-{page:04x}:{usage:04x}"


def trimmed_hex(data):
    end = len(data)
    while end and data[end - 1] == 0:
        end -= 1
    shown = bytes(data[:max(end, 1)]).hex(" ")
    return shown + (f"  (+{len(data) - end} zero bytes)" if end < len(data) else "")


def find_same(d):
    """Re-find a collection after re-enumeration (its path may change)."""
    for c in hid.enumerate(VID, PID):
        if (c["interface_number"], c["usage_page"], c["usage"]) == (d["interface_number"], d["usage_page"], d["usage"]):
            return c
    return None


def reader(d, label, log, lock, stop, t0):
    dev = hid.device()
    try:
        dev.open_path(d["path"])
    except (OSError, IOError) as e:
        with lock:
            print(f"[{label}] cannot open: {e}", flush=True)
        return
    with lock:
        print(f"[{label}] listening", flush=True)
    last = None
    try:
        while not stop.is_set():
            try:
                data = dev.read(READ_SIZE, timeout_ms=200)
            except (OSError, IOError) as e:
                if label == "keyboard":  # Windows never lets us read this one
                    with lock:
                        print(f"[{label}] read error, stopping: {e}", flush=True)
                    return
                with lock:
                    print(f"{time.monotonic() - t0:9.3f}s [{label:<8}] READ ERROR ({e}); "
                          f"waiting for re-enumeration", flush=True)
                    log.write(json.dumps({"t": round(time.monotonic() - t0, 4), "wall": time.time(),
                                          "src": label, "event": "disconnect"}) + "\n")
                    log.flush()
                dev.close()
                while not stop.is_set():
                    time.sleep(0.25)
                    again = find_same(d)
                    if not again:
                        continue
                    try:
                        dev = hid.device()
                        dev.open_path(again["path"])
                        break
                    except (OSError, IOError):
                        continue
                if stop.is_set():
                    return
                with lock:
                    print(f"{time.monotonic() - t0:9.3f}s [{label:<8}] reopened", flush=True)
                    log.write(json.dumps({"t": round(time.monotonic() - t0, 4), "wall": time.time(),
                                          "src": label, "event": "reconnect"}) + "\n")
                    log.flush()
                continue
            if not data:
                continue
            t = time.monotonic() - t0
            same = data == last
            last = data
            with lock:
                print(f"{t:9.3f}s [{label:<8}] len={len(data):<4} "
                      f"{'(repeat) ' if same else ''}{trimmed_hex(data)}", flush=True)
                log.write(json.dumps({"t": round(t, 4), "wall": time.time(), "src": label,
                                      "len": len(data), "hex": bytes(data).hex()}) + "\n")
                log.flush()
    finally:
        dev.close()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--duration", type=float, default=0, help="seconds to listen (0 = until Ctrl+C)")
    args = ap.parse_args()

    devices = hid.enumerate(VID, PID)
    if not devices:
        print("Device not found.")
        return 1

    out_dir = pathlib.Path(__file__).resolve().parent.parent / "captures"
    out_dir.mkdir(exist_ok=True)
    log_path = out_dir / time.strftime("passive_%Y%m%d_%H%M%S.jsonl")
    print(f"Logging to {log_path}", flush=True)

    stop = threading.Event()
    lock = threading.Lock()
    t0 = time.monotonic()
    with open(log_path, "a", encoding="utf-8") as log:
        threads = [threading.Thread(target=reader, args=(d, label_for(d), log, lock, stop, t0), daemon=True)
                   for d in devices]
        for th in threads:
            th.start()
        try:
            deadline = t0 + args.duration if args.duration else None
            while any(th.is_alive() for th in threads):
                if deadline and time.monotonic() >= deadline:
                    break
                time.sleep(0.2)
        except KeyboardInterrupt:
            pass
        stop.set()
        for th in threads:
            th.join(timeout=1)
    print("Stopped.", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
