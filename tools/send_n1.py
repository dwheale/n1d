#!/usr/bin/env python3
"""Build and (optionally) send CRT commands to the VSDinside N1 (USB 5548:1002).

DRY RUN BY DEFAULT: without --send the device is never opened; the packets are
only printed. With --send, each packet is written to the vendor interface
(usage page 0xFFA0), then input reports are logged for --listen seconds.

Every packet is one 1024-byte output report, sent through hidapi as 1025 bytes:
a 0x00 report-ID byte, "CRT\\0\\0", the command, its payload, zero padding.

Commands (in the order given on the command line):
  dis            CRT DIS       disconnect / reset session (M18) or "init" (mirajazz)
  connect        CRT CONNECT   connect / keepalive
  mod:N          CRT MOD 0x30+N  mode: 1 keyboard, 2 calculator, 3 software (mirajazz N1)
  lig:P          CRT LIG P     screen brightness 0-100
  cle:K          CRT CLE K     clear key image, K=0xff for all
  stp            CRT STP       commit / refresh
  han            CRT HAN       hang up
  img:K:S[:C[:L]]  CRT BAT + JPEG pages + CRT STP: SxS tile, colour C, label L, to image key K
  wait:MS        pause between packets, sends nothing

Examples:
  python send_n1.py dis connect              # print bytes only
  python send_n1.py dis connect --send --listen 20
"""
import argparse
import sys
import time

PACKET = 1024
PREFIX = b"CRT\x00\x00"


def packet(cmd, payload=b""):
    body = PREFIX + cmd + payload
    assert len(body) <= PACKET
    return b"\x00" + body + bytes(PACKET - len(body))


def render_jpeg(size, color, label):
    """Solid colour tile with a big label and an 'up' arrow, to show position and rotation."""
    import io
    from PIL import Image, ImageDraw, ImageFont

    img = Image.new("RGB", (size, size), color)
    d = ImageDraw.Draw(img)
    try:
        font = ImageFont.truetype("arial.ttf", size // 2)
    except OSError:
        font = ImageFont.load_default(size // 2)
    d.text((size / 2, size * 0.62), label, fill="white", font=font, anchor="mm")
    d.rectangle([0, 0, size - 1, size - 1], outline="yellow", width=2)  # shows exactly where the image ends
    s = size / 8  # arrow at the top edge, pointing up
    d.polygon([(size / 2, s * 0.5), (size / 2 - s, s * 1.8), (size / 2 + s, s * 1.8)], fill="white")
    buf = io.BytesIO()
    img.save(buf, "JPEG", quality=90)
    return buf.getvalue()


def image_packets(key, data):
    """BAT header (as in mirajazz: BAT 00 00 <len16be> <key>), raw 1024-byte pages, STP."""
    if len(data) > 0xFFFF:
        raise ValueError("image too large for a 16-bit length")
    pkts = [packet(b"BAT", bytes([0, 0, len(data) >> 8, len(data) & 0xFF, key]))]
    for off in range(0, len(data), PACKET):
        chunk = data[off:off + PACKET]
        pkts.append(b"\x00" + chunk + bytes(PACKET - len(chunk)))
    pkts.append(packet(b"STP"))
    return pkts


def build(token):
    name, _, arg = token.partition(":")
    if name == "img":
        # img:KEY:SIZE[:COLOR[:LABEL]]
        parts = arg.split(":")
        key, size = int(parts[0], 0), int(parts[1], 0)
        color = parts[2] if len(parts) > 2 else "red"
        label = parts[3] if len(parts) > 3 else str(key)
        if not 1 <= key <= 0xFE or not 8 <= size <= 128:
            raise ValueError("img needs KEY 1-254 and SIZE 8-128")
        return image_packets(key, render_jpeg(size, color, label))
    num = int(arg, 0) if arg else None
    if name == "dis":
        return packet(b"DIS")
    if name == "connect":
        return packet(b"CONNECT")
    if name == "mod":
        if num not in (1, 2, 3):
            raise ValueError("mod needs 1, 2 or 3")
        return packet(b"MOD", bytes([0, 0, 0x30 + num]))
    if name == "lig":
        if num is None or not 0 <= num <= 100:
            raise ValueError("lig needs 0-100")
        return packet(b"LIG", bytes([0, 0, num]))
    if name == "cle":
        if num is None or not 0 <= num <= 0xFF:
            raise ValueError("cle needs a key byte, e.g. cle:0xff")
        return packet(b"CLE", bytes([0, 0, 0, num]))
    if name == "stp":
        return packet(b"STP")
    if name == "han":
        return packet(b"HAN")
    if name == "wait":
        if num is None:
            raise ValueError("wait needs milliseconds")
        return num
    raise ValueError(f"unknown command {token!r}")


def describe(token):
    name, _, arg = token.partition(":")
    return {
        "dis": "DIS: disconnect / reset the session",
        "connect": "CONNECT: connect (and keepalive)",
        "mod": f"MOD {arg}: switch mode (1 keyboard, 2 calculator, 3 software)",
        "lig": f"LIG {arg}: screen brightness {arg}%",
        "cle": f"CLE {arg}: clear key image ({'all keys' if arg.lower() == '0xff' else 'key ' + arg})",
        "stp": "STP: commit, show pending display changes",
        "han": "HAN: hang up",
        "img": f"IMAGE {arg}: BAT header + JPEG pages + STP (key:size:colour:label)",
    }.get(name, token)


def countdown(ms):
    end = time.monotonic() + ms / 1000
    while (left := end - time.monotonic()) > 0:
        print(f"\r    ... next step in {left:4.1f} s ", end="", flush=True)
        time.sleep(min(0.1, left))
    print("\r" + " " * 40 + "\r", end="", flush=True)


def show(token, pkt):
    end = len(pkt)
    while end > 1 and pkt[end - 1] == 0:
        end -= 1
    ascii_ = "".join(chr(b) if 32 <= b < 127 else "." for b in pkt[1:end])
    print(f"  {token:<10} {len(pkt)} bytes: {pkt[:end].hex(' ')}  + {len(pkt) - end} zero bytes   |{ascii_}|")


def trimmed_hex(data):
    end = len(data)
    while end and data[end - 1] == 0:
        end -= 1
    return bytes(data[:max(end, 1)]).hex(" ") + (f"  (+{len(data) - end} zero bytes)" if end < len(data) else "")


def main():
    ap = argparse.ArgumentParser(description="CRT command sender for the N1", epilog=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("commands", nargs="+")
    ap.add_argument("--send", action="store_true", help="actually write to the device")
    ap.add_argument("--listen", type=float, default=10, help="seconds to log input reports after sending")
    ap.add_argument("--keepalive", metavar="CMD", help="command to re-send while listening, e.g. connect or lig:50")
    ap.add_argument("--every", type=float, default=8, help="keepalive interval in seconds (default 8)")
    args = ap.parse_args()

    steps = [(t, build(t)) for t in args.commands]
    keepalive = build(args.keepalive) if args.keepalive else None
    if isinstance(keepalive, int):
        ap.error("--keepalive must be a command, not wait")
    print("Packets:" if args.send else "DRY RUN, nothing sent. Packets:")
    for token, p in steps:
        if isinstance(p, int):
            print(f"  {token:<10} (pause {p} ms)")
        elif isinstance(p, list):
            jpeg_len = (p[0][11] << 8) | p[0][12]  # [0]=report id, CRT\0\0, BAT, 00 00, len hi, len lo, key
            print(f"  {token}: JPEG {jpeg_len} bytes to image key {p[0][13]}, {len(p) - 2} data page(s)")
            show("  BAT", p[0])
            for page in p[1:-1]:
                print(f"    data       1025 bytes: {page[:17].hex(' ')} ...")
            show("  stp", p[-1])
        else:
            show(token, p)
    if keepalive:
        print(f"Keepalive every {args.every:g}s while listening:")
        show(args.keepalive, keepalive)
    if not args.send:
        return 0

    import hid
    info = next((d for d in hid.enumerate(0x5548, 0x1002) if d["usage_page"] == 0xFFA0), None)
    if info is None:
        print("Vendor interface not found.")
        return 1
    dev = hid.device()
    dev.open_path(info["path"])
    t0 = time.monotonic()
    try:
        for token, p in steps:
            if isinstance(p, int):
                countdown(p)
                continue
            pkts = p if isinstance(p, list) else [p]
            n = [dev.write(x) for x in pkts]
            print(f"{time.monotonic() - t0:8.3f}s >>> {describe(token):<45} (write returned "
                  f"{n[0] if len(n) == 1 else n})", flush=True)
        print(f"Listening {args.listen:.0f}s for input reports...", flush=True)
        deadline = time.monotonic() + args.listen
        next_ka = time.monotonic() + args.every
        while time.monotonic() < deadline:
            if keepalive and time.monotonic() >= next_ka:
                next_ka += args.every
                try:
                    dev.write(keepalive)
                    print(f"{time.monotonic() - t0:8.3f}s keepalive {args.keepalive}", flush=True)
                except OSError as e:
                    print(f"{time.monotonic() - t0:8.3f}s keepalive write failed ({e})", flush=True)
            try:
                data = dev.read(1024, timeout_ms=200)
            except OSError as e:
                # Usually the device dropped off USB. Log it and wait for it to come back;
                # reopening sends nothing to the device.
                print(f"{time.monotonic() - t0:8.3f}s READ ERROR ({e}); waiting for re-enumeration", flush=True)
                dev.close()
                dev = None
                while time.monotonic() < deadline and dev is None:
                    time.sleep(0.25)
                    info = next((d for d in hid.enumerate(0x5548, 0x1002) if d["usage_page"] == 0xFFA0), None)
                    if info:
                        try:
                            dev = hid.device()
                            dev.open_path(info["path"])
                            print(f"{time.monotonic() - t0:8.3f}s reopened {info['path']!r}", flush=True)
                        except OSError:
                            dev = None
                if dev is None:
                    break
                continue
            if data:
                print(f"{time.monotonic() - t0:8.3f}s IN len={len(data)} {trimmed_hex(data)}", flush=True)
    finally:
        if dev is not None:
            dev.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
