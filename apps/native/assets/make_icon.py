"""Draw Drift's app icon and logo. Pure Python, no dependencies:

    python apps/native/assets/make_icon.py

It writes, beside this file:

- icon.png              256 px, the window icon
- icon.ico              16 to 256 px, for the Windows executable and installer
- icon-mac.png          1024 px with the margin macOS icons carry, for the .icns
- drift-icon.svg        the icon's master, 1024 units square
- drift-wordmark.svg    the wordmark "Drift" in black ink, for light grounds
- drift-wordmark-dark.svg  the same in cream ink, for dark grounds
- drift-wordmark-hero.svg, drift-wordmark-hero-dark.svg  the same with the i-dot's trail,
  for large uses (website header, print, splash); its hairlines vanish when small

The mark is an open "D": a black stem, and a red bowl that has drifted a little away from
it. The wordmark sets the same D (bowl in ink) before a geometric "rift" whose i-dot has
drifted up and to the right, in red. Each mark has one red part: the part that drifted.

All geometry is in "units" (the D is 76 units tall) and lives here; `icons::logo` in
drift-app draws the same icon and must be kept in step with `ICON` below.
"""

import math
import os
import struct
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))

INK = (0x14, 0x14, 0x14)
CREAM = (0xF2, 0xEF, 0xE8)  # the wordmark's ink on dark grounds
RED = (0xE0, 0x3A, 0x2F)
TILE = (0xF4, 0xF1, 0xEA)
RIM = (0xD9, 0xD4, 0xC8)
GHOST = (0x9A, 0x9A, 0x9A)  # the hero wordmark's ghost circle, on light or dark grounds

# The open D, in units: a stem, and a half ring off to its right. The 10-unit gap between
# them is the drift.
STEM = (40.0, 110.0, 52.0, 186.0)  # x0, y0, x1, y1
BOWL_C = (62.0, 148.0)
BOWL_R, BOWL_IR = 38.0, 26.0

ICON = {
    # The tile is a superellipse |x|^n + |y|^n = 1 (a squircle, as app icons are drawn).
    "n": 5.0,
    # The D's height as a share of the tile.
    "height": 0.55,
    # The D sits 6.5 units right of its outline's centre so it looks centred: the solid
    # stem carries more weight than the open bowl. (Set by eye; leave it.)
    "centre": (63.5, 148.0),
    # The rim, as a share of the tile, so the cream tile reads on light grounds.
    "rim": 1.0 / 256.0,
}


def hex_(c):
    return "#%02X%02X%02X" % c


# ---------------------------------------------------------------- the icon, rasterised


def icon_sampler(s):
    """A function from a point in an `s`-pixel tile to its colour (or None outside)."""
    n = ICON["n"]
    a = s / 2.0
    k = ICON["height"] * s / 76.0
    ux, uy = ICON["centre"]
    rim = max(ICON["rim"] * s, 0.75)
    ai = a - rim
    sx0, sy0, sx1, sy1 = STEM
    bx, by = BOWL_C

    def colour(x, y):
        dx, dy = abs(x - a), abs(y - a)
        if (dx / a) ** n + (dy / a) ** n > 1.0:
            return None
        # Back to units.
        u = (x - a) / k + ux
        v = (y - a) / k + uy
        if sx0 <= u <= sx1 and sy0 <= v <= sy1:
            return INK
        if u >= bx:
            r = math.hypot(u - bx, v - by)
            if BOWL_IR <= r <= BOWL_R:
                return RED
        if (dx / ai) ** n + (dy / ai) ** n > 1.0:
            return RIM
        return TILE

    return colour


def render(size, margin=0.0):
    """RGBA bytes of the icon at `size` pixels, antialiased by supersampling. `margin` is
    the clear space round the tile, as a fraction of the size."""
    off = margin * size
    s = float(size) - 2.0 * off
    colour = icon_sampler(s)
    q = 8 if size <= 64 else 4 if size <= 256 else 3
    steps = [(i + 0.5) / q for i in range(q)]
    out = bytearray()
    for j in range(size):
        for i in range(size):
            r = g = b = 0.0
            hit = 0
            for sy in steps:
                y = j + sy - off
                for sx in steps:
                    c = colour(i + sx - off, y)
                    if c is not None:
                        r += c[0]
                        g += c[1]
                        b += c[2]
                        hit += 1
            if hit == 0:
                out += b"\x00\x00\x00\x00"
                continue
            alpha = hit / (q * q)
            out += bytes(
                (round(r / hit), round(g / hit), round(b / hit), round(alpha * 255))
            )
    return bytes(out)


# ---------------------------------------------------------------- the SVG masters


def squircle_path(cx, cy, a, n, k=256):
    pts = []
    for i in range(k):
        t = 2 * math.pi * i / k
        c, sn = math.cos(t), math.sin(t)
        pts.append(
            (
                cx + a * abs(c) ** (2 / n) * (1 if c >= 0 else -1),
                cy + a * abs(sn) ** (2 / n) * (1 if sn >= 0 else -1),
            )
        )
    return "M" + " L".join("%.2f %.2f" % p for p in pts) + " Z"


def d_shapes(bowl_fill, ink_fill):
    sx0, sy0, sx1, sy1 = STEM
    bx, by = BOWL_C
    R, r = BOWL_R, BOWL_IR
    bowl = "M{x:g} {t:g} A{R:g} {R:g} 0 0 1 {x:g} {b:g} L{x:g} {ib:g} A{r:g} {r:g} 0 0 0 {x:g} {it:g} Z".format(
        x=bx, t=by - R, b=by + R, ib=by + r, it=by - r, R=R, r=r
    )
    return (
        '<rect x="%g" y="%g" width="%g" height="%g" fill="%s"/>\n'
        % (sx0, sy0, sx1 - sx0, sy1 - sy0, ink_fill)
        + '<path d="%s" fill="%s"/>\n' % (bowl, bowl_fill)
    )


def icon_svg():
    s = 1024.0
    a = s / 2
    k = ICON["height"] * s / 76.0
    ux, uy = ICON["centre"]
    rim = ICON["rim"] * s
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" '
        'width="1024" height="1024">\n'
        "<title>Drift</title>\n"
        '<path d="%s" fill="%s"/>\n' % (squircle_path(a, a, a, ICON["n"]), hex_(RIM))
        + '<path d="%s" fill="%s"/>\n'
        % (squircle_path(a, a, a - rim, ICON["n"]), hex_(TILE))
        + '<g transform="translate(%g %g) scale(%.6f) translate(%g %g)">\n'
        % (a, a, k, -ux, -uy)
        + d_shapes(hex_(RED), hex_(INK))
        + "</g>\n</svg>\n"
    )


def wordmark_svg(ink, hero=False):
    """The wordmark, cropped to its ink. The "rift" letters are 12-unit strokes, as the
    D's stem is; the D is filled shapes. `hero` adds the dot's trail (a ghost circle where
    it was and a dashed line to where it went): hairlines, for large uses only. `ink` is an
    RGB triple or any SVG paint, such as "currentColor"."""
    i = ink if isinstance(ink, str) else hex_(ink)
    trail = (
        '<circle cx="162" cy="118" r="6" fill="none" stroke="%s" stroke-width="1" '
        'stroke-dasharray="2 2"/>\n'
        '<path d="M166 113 L176 102" fill="none" stroke="%s" stroke-width="1" '
        'stroke-dasharray="3 2"/>\n' % (hex_(GHOST), hex_(RED))
        if hero
        else ""
    )
    letters = (
        # r
        '<path d="M122 134 V186 M122 162 Q122 140 146 140"/>\n'
        # i (dotless: its dot is the red one below)
        '<path d="M162 134 V186"/>\n'
        # f
        '<path d="M190 186 V132 Q190 116 208 116"/>\n'
        '<path d="M178 146 H204" stroke-width="10"/>\n'
        # t
        '<path d="M224 122 V186"/>\n'
        '<path d="M212 146 H236" stroke-width="10"/>\n'
    )
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="40 88 196 98" '
        'width="392" height="196">\n'
        "<title>Drift</title>\n"
        + d_shapes(i, i)
        + '<g fill="none" stroke="%s" stroke-width="12">\n' % i
        + letters
        + "</g>\n"
        + trail
        # The i's dot, drifted up and right from (162, 118).
        + '<circle cx="182" cy="96" r="8" fill="%s"/>\n' % hex_(RED)
        + "</svg>\n"
    )


# ---------------------------------------------------------------- file formats


def png(size, rgba):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    rows = b"".join(b"\x00" + rgba[y * size * 4:(y + 1) * size * 4] for y in range(size))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(rows, 9))
        + chunk(b"IEND", b"")
    )


def dib(size, rgba):
    """An icon image as a 32-bit bitmap (what the resource compiler expects below 256 px):
    header, rows bottom-up as BGRA, then an all-clear 1-bit mask."""
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    rows = bytearray()
    for y in range(size - 1, -1, -1):
        row = rgba[y * size * 4:(y + 1) * size * 4]
        for x in range(size):
            r, g, b, a = row[x * 4:x * 4 + 4]
            rows += bytes((b, g, r, a))
    mask = bytes(((size + 31) // 32) * 4 * size)
    return header + bytes(rows) + mask


def ico(images):
    """An .ico from (size, image bytes) pairs."""
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = len(header) + 16 * len(images)
    entries, blobs = b"", b""
    for size, data in images:
        entries += struct.pack(
            "<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset
        )
        offset += len(data)
        blobs += data
    return header + entries + blobs


def write(name, data):
    if isinstance(data, str):
        with open(os.path.join(HERE, name), "w", encoding="utf-8", newline="\n") as f:
            f.write(data)
    else:
        with open(os.path.join(HERE, name), "wb") as f:
            f.write(data)


if __name__ == "__main__":
    sizes = (16, 24, 32, 48, 64, 128, 256)
    drawn = {n: render(n) for n in sizes}
    write("icon.png", png(256, drawn[256]))
    # Bitmaps for the small sizes, PNG for 256 (the form Windows tools all accept).
    images = [(n, png(n, drawn[n]) if n == 256 else dib(n, drawn[n])) for n in sizes]
    write("icon.ico", ico(images))
    # macOS icons sit inside a margin of about a tenth of the canvas.
    write("icon-mac.png", png(1024, render(1024, margin=0.098)))
    write("drift-icon.svg", icon_svg())
    write("drift-wordmark.svg", wordmark_svg(INK))
    write("drift-wordmark-dark.svg", wordmark_svg(CREAM))
    write("drift-wordmark-hero.svg", wordmark_svg(INK, hero=True))
    write("drift-wordmark-hero-dark.svg", wordmark_svg(CREAM, hero=True))
    print("wrote icon.png, icon.ico, icon-mac.png and the five SVG masters")
