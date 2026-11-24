#!/usr/bin/env python3
"""Work out a wallpaper's glass for `src/scenes.rs`: the `dim` and `frost` in `photo(dim, frost)`.

    dev/scene-glass.py                     # every wallpaper scene in src/scenes.rs
    dev/scene-glass.py nature-coast        # just these scenes

Needs ImageMagick (`magick`). It shrinks each image to 48x30, which is close to how the glass
blurs it, and takes the colour at the 85th percentile of brightness: roughly the brightest place
an item ends up over. Then it finds the brightest `frost` (how bright the scene shows through the
glass, in percent) that keeps secondary text (--ink-2) at 4.5:1 there, with the glass tint at 30%.
`dim` darkens the whole scene, which is what the board title sits on, so brighter images get more.
"""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
INK_2 = 0.78  # --ink-2 in static/app.css
GLASS = 0.30  # the tint in photo() in src/scenes.rs
SHEEN = 0.05  # the white gradient on .glass, on average


def linear(v):
    v /= 255
    return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4


def luminance(c):
    return 0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])


def contrast(a, b):
    a, b = luminance(a), luminance(b)
    return (max(a, b) + 0.05) / (min(a, b) + 0.05)


def pane(px, tint, dim, frost):
    c = [min(255, p * (1 - dim) * frost) for p in px]
    c = [x * (1 - GLASS) + t * GLASS for x, t in zip(c, tint)]
    return [x * (1 - SHEEN) + 255 * SHEEN for x in c]


def ink2_contrast(px, tint, ink, dim, frost):
    p = pane(px, tint, dim, frost)
    return contrast([i * INK_2 + x * (1 - INK_2) for i, x in zip(ink, p)], p)


def hexrgb(h):
    return tuple(int(h[i : i + 2], 16) for i in (1, 3, 5))


def main():
    src = (ROOT / "src/scenes.rs").read_text()
    # One scene's fields at a time: a painted scene (no image) mustn't borrow the next one's.
    pattern = r'id: "([^"]+)"[^{}]*?tint: "([^"]+)"[^{}]*?ink: "([^"]+)"[^{}]*?image: Some\("([^"]+)"\)'
    scenes = {m[1]: (tuple(map(int, m[2].split())), hexrgb(m[3]), m[4]) for m in re.finditer(pattern, src)}
    wanted = sys.argv[1:] or sorted(scenes)
    for sid in wanted:
        if sid not in scenes:
            sys.exit(f"No wallpaper scene called {sid}.")
        tint, ink, image = scenes[sid]
        out = subprocess.run(
            ["magick", str(ROOT / "static/wallpapers" / image), "-resize", "48x30!", "-depth", "8", "txt:-"],
            capture_output=True, text=True, check=True,
        ).stdout
        pixels = sorted((tuple(map(int, m)) for m in re.findall(r": \((\d+),(\d+),(\d+)\)", out)), key=luminance)
        bright, middle = pixels[int(0.85 * len(pixels))], pixels[len(pixels) // 2]
        m = luminance(middle)
        dim = 10 if m < 0.2 else 15 if m < 0.4 else 20
        frost = next((f for f in range(100, 19, -5) if ink2_contrast(bright, tint, ink, dim / 100, f / 100) >= 4.5), 20)
        print(f"{sid}: photo({dim}, {frost})")


if __name__ == "__main__":
    main()
