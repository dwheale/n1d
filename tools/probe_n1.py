#!/usr/bin/env python3
"""Read-only probe for the VSDinside Stream Controller N1 (USB 5548:1002).

Lists every HID interface / top-level collection the OS exposes for the
device, then dumps each one's report descriptor and the report sizes it
declares.

Nothing is sent to the device. Opening a HID handle does not generate USB
traffic, and the descriptor comes from OS-side caches:
  - Windows: rebuilt by hidapi from the driver's preparsed data
             (equivalent to the original, but not always byte-identical)
  - macOS:   IORegistry property kIOHIDReportDescriptorKey
  - Linux:   sysfs report_descriptor
No reads, writes, feature reports or output reports are issued.

Requires: pip install "hidapi>=0.14"   (the cython-hidapi package, module `hid`)
Usage:    python probe_n1.py [--vid 0x5548 --pid 0x1002]
"""
import argparse
import sys

import hid

MAIN_TAGS = {0x8: "Input", 0x9: "Output", 0xB: "Feature", 0xA: "Collection", 0xC: "End Collection"}
GLOBAL_TAGS = {0x0: "Usage Page", 0x1: "Logical Min", 0x2: "Logical Max", 0x3: "Physical Min",
               0x4: "Physical Max", 0x5: "Unit Exponent", 0x6: "Unit", 0x7: "Report Size",
               0x8: "Report ID", 0x9: "Report Count", 0xA: "Push", 0xB: "Pop"}
LOCAL_TAGS = {0x0: "Usage", 0x1: "Usage Min", 0x2: "Usage Max"}
COLLECTION_KINDS = {0: "Physical", 1: "Application", 2: "Logical", 3: "Report",
                    4: "Named Array", 5: "Usage Switch", 6: "Usage Modifier"}
USAGE_PAGES = {0x01: "Generic Desktop", 0x07: "Keyboard/Keypad", 0x08: "LED",
               0x09: "Button", 0x0C: "Consumer"}


def page_name(page):
    if page >= 0xFF00:
        return f"Vendor 0x{page:04X}"
    return USAGE_PAGES.get(page, f"0x{page:04X}")


def walk_descriptor(desc):
    """Print a decoded item listing and return {(kind, report_id): bits}."""
    sizes = {}
    g = {"size": 0, "count": 0, "id": 0}
    stack = []
    depth = 0
    i = 0
    while i < len(desc):
        prefix = desc[i]
        if prefix == 0xFE:  # long item: FE <len> <tag> <data...>
            print(f"    {'  ' * depth}(long item, {desc[i + 1]} bytes)")
            i += 3 + desc[i + 1]
            continue
        n = (0, 1, 2, 4)[prefix & 3]
        typ = (prefix >> 2) & 3
        tag = prefix >> 4
        raw = bytes(desc[i:i + 1 + n])
        val = int.from_bytes(raw[1:], "little")
        i += 1 + n

        if typ == 0:
            name = MAIN_TAGS.get(tag, f"Main 0x{tag:X}")
            if tag == 0xC:
                depth = max(depth - 1, 0)
            label = name
            if tag == 0xA:
                label += f" ({COLLECTION_KINDS.get(val, hex(val))})"
            elif tag in (0x8, 0x9, 0xB):
                bits = g["size"] * g["count"]
                const = "Const" if val & 1 else "Data"
                var = "Var" if val & 2 else "Array"
                label += f" ({const},{var})  -> {g['count']} x {g['size']} bits"
                key = (name, g["id"])
                sizes[key] = sizes.get(key, 0) + bits
        elif typ == 1:
            name = GLOBAL_TAGS.get(tag, f"Global 0x{tag:X}")
            label = f"{name} {page_name(val) if tag == 0 else val}"
            if tag == 0x7:
                g["size"] = val
            elif tag == 0x8:
                g["id"] = val
            elif tag == 0x9:
                g["count"] = val
            elif tag == 0xA:
                stack.append(dict(g))
            elif tag == 0xB and stack:
                g = stack.pop()
        else:
            name = LOCAL_TAGS.get(tag, f"Local 0x{tag:X}")
            label = f"{name} 0x{val:X}"

        print(f"    {raw.hex(' '):<15} {'  ' * depth}{label}")
        if typ == 0 and tag == 0xA:
            depth += 1
    return sizes


def describe_sizes(sizes):
    if not sizes:
        print("    (no Input/Output/Feature items)")
        return
    uses_ids = any(rid for _, rid in sizes)
    for (kind, rid), bits in sorted(sizes.items()):
        nbytes = (bits + 7) // 8
        # hidapi buffers always carry a leading report-ID byte (0 when IDs are unused).
        wire = nbytes + 1 if uses_ids else nbytes
        print(f"    {kind:<8} report ID {rid:>3}: {nbytes:>5} bytes payload, "
              f"{wire:>5} bytes on the wire, hidapi buffer {nbytes + 1} bytes")


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--vid", type=lambda s: int(s, 0), default=0x5548)
    ap.add_argument("--pid", type=lambda s: int(s, 0), default=0x1002)
    args = ap.parse_args()

    print(f"hid module version: {getattr(hid, '__version__', 'unknown')}  python {sys.version.split()[0]}  "
          f"platform {sys.platform}")
    if not hasattr(hid.device, "get_report_descriptor"):
        print("WARNING: this hidapi build has no get_report_descriptor(); install hidapi>=0.14")

    devices = hid.enumerate(args.vid, args.pid)
    if not devices:
        print(f"No HID devices found for {args.vid:04X}:{args.pid:04X}. Is the USB switch on this computer?")
        return 1

    devices.sort(key=lambda d: (d["interface_number"], d["usage_page"], d["usage"]))
    print(f"\nFound {len(devices)} HID collection(s) for {args.vid:04X}:{args.pid:04X}\n")

    for n, d in enumerate(devices):
        path = d["path"]
        path_s = path.decode(errors="replace") if isinstance(path, bytes) else str(path)
        print(f"=== [{n}] interface {d['interface_number']}  "
              f"usage_page 0x{d['usage_page']:04X} ({page_name(d['usage_page'])})  usage 0x{d['usage']:04X}")
        print(f"    path:         {path_s}")
        print(f"    manufacturer: {d.get('manufacturer_string')!r}")
        print(f"    product:      {d.get('product_string')!r}")
        print(f"    serial:       {d.get('serial_number')!r}")
        print(f"    release:      0x{d.get('release_number', 0):04X}")
        if "bus_type" in d:
            print(f"    bus_type:     {d['bus_type']}")

        if not hasattr(hid.device, "get_report_descriptor"):
            print()
            continue

        dev = hid.device()
        try:
            dev.open_path(path)
            desc = dev.get_report_descriptor()
        except (OSError, IOError, ValueError) as e:
            # Windows denies handles to keyboard collections; that's expected.
            print(f"    descriptor:   unavailable ({e})\n")
            continue
        finally:
            try:
                dev.close()
            except Exception:
                pass

        print(f"    descriptor:   {len(desc)} bytes")
        print("    raw: " + bytes(desc).hex(" "))
        print("    decoded:")
        sizes = walk_descriptor(desc)
        print("    report sizes:")
        describe_sizes(sizes)
        print()
    return 0


if __name__ == "__main__":
    sys.exit(main())
