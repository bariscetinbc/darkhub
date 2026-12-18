#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Draws DarkHub's icon (a red chat ring with a dot, on black) for every system, from one set of shapes.

Run from the project's folder: python3 tools/icon.py   (needs pycairo)
Writes assets/icon.svg, icon.png (512), icon-1024.png (macOS), icon.ico (Windows) and Android's
launcher and notification icons.
"""
import io, math, struct
from pathlib import Path
import cairo

BLACK, RED, BRIGHT = "#050505", "#E11D2A", "#FF4A4A"
# In a 512 x 512 square: the plate, the ring, its tail and the dot.
PLATE = (16, 16, 480, 112)                       # x, y, side, corner
RING, HOLE, DOT = 150, 102.5, 36                 # radii around the middle (256, 256)
TAIL = ((131, 340), (91, 421), (187, 389))
root = Path(__file__).resolve().parent.parent
rgb = lambda h: tuple(int(h[i:i + 2], 16) / 255 for i in (1, 3, 5))


def mark(c, ring, dot):
    c.set_source_rgb(*rgb(ring))
    c.set_fill_rule(cairo.FILL_RULE_EVEN_ODD)
    c.new_path(); c.arc(256, 256, RING, 0, 2 * math.pi); c.new_sub_path(); c.arc(256, 256, HOLE, 0, 2 * math.pi); c.fill()
    c.move_to(*TAIL[0]); c.line_to(*TAIL[1]); c.line_to(*TAIL[2]); c.close_path(); c.fill()
    c.set_source_rgb(*rgb(dot)); c.arc(256, 256, DOT, 0, 2 * math.pi); c.fill()


def png(size, path=None):
    # Drawn four times as large, then scaled down, so small sizes stay smooth.
    k = 4 if size < 512 else 1
    s = cairo.ImageSurface(cairo.FORMAT_ARGB32, size * k, size * k)
    c = cairo.Context(s); c.scale(size * k / 512, size * k / 512)
    x, y, w, r = PLATE
    c.set_source_rgb(*rgb(BLACK))
    for cx, cy, a in ((x + w - r, y + r, -90), (x + w - r, y + w - r, 0), (x + r, y + w - r, 90), (x + r, y + r, 180)):
        c.arc(cx, cy, r, math.radians(a), math.radians(a + 90))
    c.close_path(); c.fill()
    mark(c, RED, BRIGHT)
    if k > 1:
        o = cairo.ImageSurface(cairo.FORMAT_ARGB32, size, size); c = cairo.Context(o); c.scale(1 / k, 1 / k)
        c.set_source_surface(s); c.get_source().set_filter(cairo.FILTER_BEST); c.paint(); s = o
    b = io.BytesIO(); s.write_to_png(b)
    if path:
        path.write_bytes(b.getvalue())
    return b.getvalue()


def dib(size):
    """A picture the way Windows' older tools want it in an .ico: bottom-up BGRA, then an empty mask."""
    s = cairo.ImageSurface.create_from_png(io.BytesIO(png(size))); raw, stride = bytes(s.get_data()), s.get_stride()
    rows = []
    for y in range(size - 1, -1, -1):
        row = bytearray(raw[y * stride:y * stride + size * 4])
        for i in range(0, len(row), 4):
            a = row[i + 3]
            if 0 < a < 255:
                row[i:i + 3] = bytes(min(255, v * 255 // a) for v in row[i:i + 3])
        rows.append(bytes(row))
    mask = bytes(((size + 31) // 32) * 4 * size)
    return struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0) + b"".join(rows) + mask


def ico(path, sizes=(16, 20, 24, 32, 40, 48, 64, 128, 256)):
    pics = [png(n) if n == 256 else dib(n) for n in sizes]; at = 6 + 16 * len(pics); head = struct.pack("<HHH", 0, 1, len(pics))
    for n, p in zip(sizes, pics):
        head += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(p), at); at += len(p)
    path.write_bytes(head + b"".join(pics))


def vector(path, size, scale, ring, dot):
    t = size / 2 - 256 * scale
    circle = lambda r: f"M256,{256 - r}a{r},{r} 0 1,1 -0.01,0z"
    tail = "M{},{}L{},{}L{},{}z".format(*(v for p in TAIL for v in p))
    path.write_text(f'''<?xml version="1.0" encoding="utf-8"?>
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="{size}dp" android:height="{size}dp" android:viewportWidth="{size}" android:viewportHeight="{size}">
    <group android:scaleX="{scale}" android:scaleY="{scale}" android:translateX="{t:.3f}" android:translateY="{t:.3f}">
        <path android:fillColor="{ring}" android:fillType="evenOdd" android:pathData="{circle(RING)}{circle(HOLE)}" />
        <path android:fillColor="{ring}" android:pathData="{tail}" />
        <path android:fillColor="{dot}" android:pathData="{circle(DOT)}" />
    </group>
</vector>
''')


x, y, w, r = PLATE
(root / "assets/icon.svg").write_text(f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">
  <rect x="{x}" y="{y}" width="{w}" height="{w}" rx="{r}" fill="{BLACK}"/>
  <path d="M{' L'.join(f'{a} {b}' for a, b in TAIL)} Z" fill="{RED}"/>
  <circle cx="256" cy="256" r="{(RING + HOLE) / 2}" fill="none" stroke="{RED}" stroke-width="{RING - HOLE}"/>
  <circle cx="256" cy="256" r="{DOT}" fill="{BRIGHT}"/>
</svg>
''')
png(512, root / "assets/icon.png")
png(1024, root / "assets/icon-1024.png")
ico(root / "assets/icon.ico")
res = root / "android/app/src/main/res"
for d, n in (("mdpi", 48), ("hdpi", 72), ("xhdpi", 96), ("xxhdpi", 144), ("xxxhdpi", 192)):
    png(n, res / f"mipmap-{d}/ic_launcher.png")
vector(res / "drawable/ic_launcher_foreground.xml", 108, 0.15, RED, BRIGHT)
vector(res / "drawable/ic_launcher_mono.xml", 108, 0.15, "#FFFFFF", "#FFFFFF")
vector(res / "drawable/ic_notify.xml", 24, 0.066, "#FFFFFF", "#FFFFFF")
(res / "values/colors.xml").write_text(f'''<?xml version="1.0" encoding="utf-8"?>
<resources>
    <color name="icon_background">{BLACK}</color>
    <color name="icon_red">{RED}</color>
    <color name="accent">#00A884</color>
</resources>
''')
