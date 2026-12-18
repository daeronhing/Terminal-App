"""Generate assets/icon.png (256px) and assets/icon.ico (16-256px) for rterm.

Pure standard library (zlib + struct), so it runs on any Python 3.
Draws a rounded dark tile with a blue ">" prompt chevron and a light "_" cursor.
"""

import math
import struct
import zlib
from pathlib import Path

BG_TOP = (0x2b, 0x2f, 0x3a)
BG_BOTTOM = (0x16, 0x18, 0x1e)
ACCENT = (0x4a, 0x9e, 0xff)
CURSOR = (0xf2, 0xf2, 0xf2)


def seg_dist(px, py, ax, ay, bx, by):
    """Distance from point to line segment a-b."""
    vx, vy = bx - ax, by - ay
    t = max(0.0, min(1.0, ((px - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy)))
    return math.hypot(px - (ax + t * vx), py - (ay + t * vy))


def sample(x, y):
    """Colour (r, g, b, a) at unit-square coordinates (0..1)."""
    # Rounded-square tile.
    r = 0.2
    m = 0.04
    qx = max(abs(x - 0.5) - (0.5 - m - r), 0.0)
    qy = max(abs(y - 0.5) - (0.5 - m - r), 0.0)
    if math.hypot(qx, qy) > r:
        return (0, 0, 0, 0)
    t = (y - m) / (1 - 2 * m)
    col = tuple(int(BG_TOP[i] + (BG_BOTTOM[i] - BG_TOP[i]) * t) for i in range(3))
    # ">" chevron.
    w = 0.055
    if seg_dist(x, y, 0.24, 0.30, 0.46, 0.50) < w or seg_dist(x, y, 0.46, 0.50, 0.24, 0.70) < w:
        return (*ACCENT, 255)
    # "_" cursor.
    if 0.52 <= x <= 0.78 and 0.64 <= y <= 0.74:
        return (*CURSOR, 255)
    return (*col, 255)


def render(size, ss=4):
    rows = []
    for py in range(size):
        row = bytearray()
        for px in range(size):
            acc = [0, 0, 0, 0]
            for sy in range(ss):
                for sx in range(ss):
                    c = sample((px + (sx + 0.5) / ss) / size, (py + (sy + 0.5) / ss) / size)
                    a = c[3]
                    acc[0] += c[0] * a
                    acc[1] += c[1] * a
                    acc[2] += c[2] * a
                    acc[3] += a
            n = ss * ss
            a = acc[3]
            if a:
                row += bytes((acc[0] // a, acc[1] // a, acc[2] // a, a // n))
            else:
                row += b"\0\0\0\0"
        rows.append(bytes(row))
    return rows


def png(size, rows):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    raw = b"".join(b"\0" + r for r in rows)
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def ico(images):
    """images: list of (size, png_bytes). PNG-compressed ICO entries (Vista+)."""
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries, blobs = b"", b""
    for size, data in images:
        dim = 0 if size >= 256 else size
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset + len(blobs))
        blobs += data
    return header + entries + blobs


def main():
    out = Path(__file__).resolve().parent.parent / "assets"
    out.mkdir(exist_ok=True)
    images = []
    for size in (16, 24, 32, 48, 64, 128, 256):
        data = png(size, render(size, ss=4 if size <= 64 else 2))
        images.append((size, data))
        if size == 256:
            (out / "icon.png").write_bytes(data)
    (out / "icon.ico").write_bytes(ico(images))
    print("wrote", out / "icon.png", "and", out / "icon.ico")


if __name__ == "__main__":
    main()
