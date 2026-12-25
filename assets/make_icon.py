"""Draws icon.ico and icon.png: a snowman looking out of a screen. Needs Pillow."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

S = 1024
here = Path(__file__).parent
atlas = Image.open(here / "snow" / "atlas.png").convert("RGBA")

sky = Image.new("RGBA", (S, S))
d = ImageDraw.Draw(sky)
for y in range(S):
    t = y / S
    d.line((0, y, S, y), fill=(int(24 + 30 * t), int(58 + 78 * t), int(128 + 84 * t), 255))
for x, y, size, sprite in [(120, 120, 170, 3), (730, 90, 190, 4), (90, 440, 130, 0), (800, 380, 140, 7)]:
    flake = atlas.crop((sprite * 96, 0, sprite * 96 + 96, 96)).resize((size, size), Image.LANCZOS)
    sky.alpha_composite(flake, (x, y))


def ball(cx, cy, r):
    side = int(r * 128 / 59.5)
    for left in (0, 128):
        part = atlas.crop((left, 128, left + 128, 256)).resize((side, side), Image.LANCZOS)
        sky.alpha_composite(part, (cx - side // 2, cy - side // 2)) if cy + side // 2 <= S else sky.paste(
            part, (cx - side // 2, cy - side // 2), part)


shade = Image.new("RGBA", (S, S))
ImageDraw.Draw(shade).ellipse((205, 235, 819, 849), fill=(6, 20, 60, 150))
sky.alpha_composite(shade.filter(ImageFilter.GaussianBlur(28)))
ball(512, 1080, 400)
ball(512, 500, 300)
d = ImageDraw.Draw(sky)
coal = (22, 22, 28, 255)
for x in (395, 640):
    d.ellipse((x - 44, 380, x + 44, 468), fill=coal)
    d.ellipse((x - 24, 392, x + 4, 420), fill="white")
d.polygon([(500, 470), (850, 578), (500, 592)], fill=(204, 87, 15, 255))
d.ellipse((452, 470, 548, 592), fill=(204, 87, 15, 255))
d.polygon([(500, 470), (850, 578), (500, 556)], fill=(245, 120, 28, 255))
d.ellipse((452, 470, 548, 566), fill=(245, 120, 28, 255))
for x, y in [(362, 612), (426, 668), (505, 690), (584, 676), (650, 628)]:
    d.ellipse((x - 21, y - 21, x + 21, y + 21), fill=coal)

mask = Image.new("L", (S, S))
ImageDraw.Draw(mask).rounded_rectangle((24, 24, S - 24, S - 24), 220, fill=255)
img = Image.new("RGBA", (S, S))
img.paste(sky, (0, 0), mask)
img.resize((256, 256), Image.LANCZOS).save(here / "icon.png")
img.save(here / "icon.ico", sizes=[(n, n) for n in (16, 20, 24, 32, 48, 64, 256)])
