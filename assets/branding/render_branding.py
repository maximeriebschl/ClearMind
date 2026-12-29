"""Renders the ClearMind logo from the same geometry as clearmind.svg.

Usage: python render_branding.py
Outputs: clearmind.png (512x512) and clearmind.ico (16/24/32/48/64/128/256).
Requires Pillow.
"""

from __future__ import annotations

import math
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent

LIGHT_BLUE = (0x65, 0xB7, 0xF0, 255)
DARK_BLUE = (0x17, 0x32, 0x4D, 255)
PALE = (0xEA, 0xF6, 0xFF, 255)


def arc_points(cx: float, cy: float, radius: float, start_deg: float, end_deg: float, steps: int = 180):
    """Points along a circular arc, angles in standard screen coordinates
    (0 deg = right, clockwise positive because y grows downwards)."""
    pts = []
    for i in range(steps + 1):
        t = i / steps
        angle = math.radians(start_deg + (end_deg - start_deg) * t)
        pts.append((cx + radius * math.cos(angle), cy + radius * math.sin(angle)))
    return pts


def draw_logo(size: int) -> Image.Image:
    ss = 4  # supersampling factor
    s = size * ss
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    def sc(v: float) -> float:
        return v * s / 256.0

    # Rounded square
    draw.rounded_rectangle(
        [sc(8), sc(8), sc(248), sc(248)], radius=sc(56), fill=LIGHT_BLUE
    )

    # Open circle: SVG path M 169.5 190.2 A 82 82 0 1 0 86.5 190.2
    # Centre (128,128), r=82, from angle ~51.7 deg clockwise? In SVG, y grows
    # down; sweep flag 0 means counter-clockwise in screen coordinates.
    # Start (169.5, 190.2) is at angle atan2(62.2, 41.5) = 56.3 deg,
    # end (86.5, 190.2) at 123.7 deg. Large arc goes from 56.3 deg through
    # 0/360 down to 123.7 deg (the long way, sweep 0 = decreasing angle).
    r = sc(82)
    stroke = sc(20)
    cx, cy = sc(128), sc(128)
    start_deg = math.degrees(math.atan2(190.2 - 128, 169.5 - 128))
    end_deg = math.degrees(math.atan2(190.2 - 128, 86.5 - 128))
    # Screen angle for SVG sweep 0: go from start_deg down to end_deg - 360.
    pts = arc_points(cx, cy, r, start_deg, end_deg - 360.0, steps=360)
    # Draw as a thick polyline using circles and quads for smooth joins.
    half = stroke / 2
    for i in range(len(pts) - 1):
        (x1, y1), (x2, y2) = pts[i], pts[i + 1]
        dx, dy = x2 - x1, y2 - y1
        length = math.hypot(dx, dy)
        if length == 0:
            continue
        nx, ny = -dy / length * half, dx / length * half
        draw.polygon(
            [(x1 + nx, y1 + ny), (x2 + nx, y2 + ny), (x2 - nx, y2 - ny), (x1 - nx, y1 - ny)],
            fill=DARK_BLUE,
        )
    for (x, y) in pts[::10]:
        draw.ellipse([x - half, y - half, x + half, y + half], fill=DARK_BLUE)
    # Round line caps at both ends.
    for (x, y) in (pts[0], pts[-1]):
        draw.ellipse([x - half, y - half, x + half, y + half], fill=DARK_BLUE)

    # Reduced horizon line
    hy = sc(150)
    hh = sc(14) / 2
    draw.rounded_rectangle([sc(84), hy - hh, sc(172), hy + hh], radius=hh, fill=DARK_BLUE)

    # Light point (drawn after the horizon so it sits in front)
    lr = sc(15)
    lx, ly = sc(128), sc(128)
    draw.ellipse([lx - lr, ly - lr, lx + lr, ly + lr], fill=PALE)

    return img.resize((size, size), Image.LANCZOS)


def main() -> None:
    png = draw_logo(512)
    png.save(HERE / "clearmind.png", format="PNG")
    ico_sizes = [16, 24, 32, 48, 64, 128, 256]
    frames = [draw_logo(sz) for sz in ico_sizes]
    frames[-1].save(
        HERE / "clearmind.ico",
        format="ICO",
        sizes=[(sz, sz) for sz in ico_sizes],
        append_images=frames[:-1],
    )
    # Also save a small preview for documentation.
    png.resize((128, 128), Image.LANCZOS).save(HERE / "clearmind-128.png", format="PNG")
    print("written:", HERE / "clearmind.png", HERE / "clearmind.ico")


if __name__ == "__main__":
    main()
