#!/usr/bin/env python3
"""Generates a pure-Python PNG iconset (no Pillow required) for Meridian.icns."""
import math
import os
import struct
import sys
import zlib


def write_png(path: str, size: int) -> None:
    w = h = size
    rows = bytearray()
    cx = cy = (size - 1) / 2.0
    r_outer = size * 0.44
    r_ring = size * 0.30

    for y in range(h):
        rows.append(0)  # filter byte
        for x in range(w):
            dx = x - cx
            dy = y - cy
            d = math.hypot(dx, dy)
            # Rounded-square app icon silhouette
            rx = abs(dx) / (size * 0.46)
            ry = abs(dy) / (size * 0.46)
            squircle = (rx**4 + ry**4) ** 0.25

            if squircle > 1.0:
                rows.extend((0, 0, 0, 0))
                continue

            # Deep slate gradient background
            t = y / max(1, h - 1)
            r = int(15 + 10 * t)
            g = int(23 + 18 * t)
            b = int(42 + 28 * t)

            # Outer compass ring
            if abs(d - r_ring) <= max(1.5, size * 0.032):
                r, g, b = 56, 189, 248

            # Compass needle (diagonal diamond)
            u = (dx + dy) / 1.4142
            v = (-dx + dy) / 1.4142
            if abs(u) / (r_outer * 0.56) + abs(v) / (r_outer * 0.22) <= 1.0:
                if u <= 0:
                    r, g, b = 56, 189, 248  # North pointer cyan
                else:
                    r, g, b = 226, 232, 240  # South pointer silver

            rows.extend((r, g, b, 255))

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)


def main() -> None:
    out_dir = sys.argv[1] if len(sys.argv) > 1 else "Meridian.iconset"
    os.makedirs(out_dir, exist_ok=True)
    specs = [
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    ]
    for name, sz in specs:
        write_png(os.path.join(out_dir, name), sz)
    print(f"Generated {len(specs)} icon PNGs in {out_dir}")


if __name__ == "__main__":
    main()
