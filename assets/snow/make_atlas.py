"""Draws atlas.png: flakes, snowballs, shadows and the paper-like texture of lying snow.

    python make_atlas.py        (needs numpy and pillow)

Layout, in pixels: eight flakes of 16x16 at (0, 0); at y = 32 five cells of 192x192 with
three lumpy balls, the shade on a ball and the shadow under a ball; the texture, 256x256
and seamless, at (0, 256). The gaps keep them from bleeding into each other.
"""
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

rng = np.random.default_rng(12)
PAPER = np.array([235, 235, 232], float)
BALL, RADIUS, TILE = 192, 88, 256


def fibres(size, count, length, wrap=True):
    """Short curved strokes, around 0, as if drawn with a dry crayon."""
    s = 3
    layers = []
    for _ in range(2):
        im = Image.new("L", (size * s * 3, size * s * 3), 0)
        d = ImageDraw.Draw(im)
        for _ in range(count):
            x, y = rng.uniform(0, size * s, 2)
            a = rng.normal(-0.9, 0.7)
            bend = rng.normal(0, 0.25)
            pts = [(x, y)]
            for _ in range(5):
                a += bend / 5
                x += np.cos(a) * length * s / 5
                y += np.sin(a) * length * s / 5
                pts.append((x, y))
            v = int(rng.uniform(60, 200))
            for ox in range(3):
                for oy in range(3):
                    d.line([(px + ox * size * s, py + oy * size * s) for px, py in pts], fill=v, width=s)
        im = im.crop((size * s, size * s, size * s * 2, size * s * 2)).resize((size, size), Image.LANCZOS)
        layers.append(np.asarray(im, float) / 255)
    out = layers[0] - layers[1]
    return out - out.mean()


def rgba(rgb, alpha):
    a = np.clip(alpha, 0, 1)[..., None] * 255
    return Image.fromarray(np.concatenate([np.clip(rgb, 0, 255), a], -1).round().astype("uint8"), "RGBA")


def lump(size, radius, wobble, k=6):
    """Alpha of a not quite round shape."""
    s = 4
    n = size * s
    y, x = np.mgrid[0:n, 0:n] + 0.5 - n / 2
    t = np.arctan2(y, x)
    r = np.ones_like(t)
    for h in range(2, k):
        r += wobble / (h - 1) * rng.uniform(0.4, 1) * np.cos(h * t + rng.uniform(0, 6.3))
    a = (np.hypot(x, y) < radius * s * r / r.max()) * 255
    return np.asarray(Image.fromarray(a.astype("uint8")).resize((size, size), Image.LANCZOS), float) / 255


atlas = Image.new("RGBA", (1024, 512))

for i in range(8):
    big = Image.new("L", (256, 256), 0)
    d = ImageDraw.Draw(big)
    if i < 5:  # clumps: a few grains that stuck together
        for _ in range(rng.integers(3, 6)):
            c = 128 + rng.normal(0, 34, 2)
            r = rng.uniform(26, 52)
            turn = [(c[0] + np.cos(a) * r * rng.uniform(0.75, 1.15), c[1] + np.sin(a) * r * rng.uniform(0.75, 1.15))
                    for a in np.linspace(0, 6.28, 8)[:-1]]
            d.polygon(turn, fill=int(rng.uniform(190, 255)))
    else:  # small crystals
        for arm in range(6):
            a = arm * np.pi / 3 + 0.2
            at = lambda r, o=0.0: (128 + np.cos(a + o) * r, 128 + np.sin(a + o) * r)
            d.line([(128, 128), at(112)], fill=255, width=20)
            if i > 5:
                for o in (-0.42, 0.42):
                    d.line([at(58), at(98, o)], fill=235, width=16)
        d.ellipse((104, 104, 152, 152), fill=255)
    small = big.filter(ImageFilter.GaussianBlur(5)).resize((16, 16), Image.BOX)
    a = np.asarray(small, float) / 255
    atlas.paste(rgba(np.ones((16, 16, 3)) * [246, 247, 248], a * 1.1), (i * 16, 0))

for i in range(3):
    tex = fibres(BALL, 1500, 12)
    rgb = PAPER + tex[..., None] * 11
    atlas.paste(rgba(rgb, lump(BALL, RADIUS + 2, 0.030)), (i * BALL, 32))

y, x = (np.mgrid[0:BALL, 0:BALL] + 0.5 - BALL / 2) / RADIUS
grain = fibres(BALL, 2200, 13)
dist = np.hypot(x, y)
# A crescent on the lower right, with a rough inner edge.
crescent = np.clip((np.hypot(x + 0.42, y + 0.30) - 0.90 + grain * 0.55) / 0.5, 0, 1)
fade = np.clip((1.0 - dist) / 0.05, 0, 1)
atlas.paste(rgba(np.ones((BALL, BALL, 3)) * [120, 124, 132], crescent * fade * 0.30), (3 * BALL, 32))
under = np.clip(1 - np.hypot(x, y * 1.0), 0, 1) ** 1.2 * (0.8 + grain * 0.8)
atlas.paste(rgba(np.ones((BALL, BALL, 3)) * [120, 124, 132], under * 0.55), (4 * BALL, 32))

atlas.paste(rgba(PAPER + fibres(TILE, 2600, 12)[..., None] * 13, np.ones((TILE, TILE))), (0, 256))
atlas.save(Path(__file__).with_name("atlas.png"), optimize=True)
