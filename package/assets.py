"""Draws the pictures of the Store package into package/Assets.

Needs Pillow: python -m pip install pillow
"""

from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).parent / "Assets"
N = 1024
TILE = (40, 40, 44, 255)
WHITE = (255, 255, 255, 255)


def tunnel(size):
    """The tunnel mark on its dark tile, which keeps it visible on light and dark."""
    im = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([0, 0, N - 1, N - 1], radius=220, fill=TILE)
    cx, cy, bottom, w = N / 2, N * 0.52, N * 0.78, 80
    for r in (310, 150):
        d.arc([cx - r, cy - r, cx + r, cy + r], 180, 360, fill=WHITE, width=w)
        d.rectangle([cx - r, cy - 2, cx - r + w, bottom], fill=WHITE)
        d.rectangle([cx + r - w, cy - 2, cx + r, bottom], fill=WHITE)
    return im.resize((size, size), Image.LANCZOS)


def tile(width, height):
    """The mark in the middle of a wider or larger tile."""
    im = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    mark = tunnel(round(min(width, height) * 0.66))
    im.paste(mark, ((width - mark.width) // 2, (height - mark.height) // 2), mark)
    return im


def save(im, name):
    im.save(OUT / name, optimize=True)


for scale in (100, 200):
    k = scale / 100
    save(tunnel(round(44 * k)), f"Square44x44Logo.scale-{scale}.png")
    save(tunnel(round(150 * k)), f"Square150x150Logo.scale-{scale}.png")
    save(tunnel(round(71 * k)), f"SmallTile.scale-{scale}.png")
    save(tile(round(310 * k), round(310 * k)), f"LargeTile.scale-{scale}.png")
    save(tile(round(310 * k), round(150 * k)), f"Wide310x150Logo.scale-{scale}.png")
    save(tunnel(round(50 * k)), f"StoreLogo.scale-{scale}.png")
# The taskbar and the Start menu take these as they are.
for size in (16, 24, 32, 48, 256):
    save(tunnel(size), f"Square44x44Logo.targetsize-{size}.png")
    save(tunnel(size), f"Square44x44Logo.altform-unplated_targetsize-{size}.png")
    save(tunnel(size), f"Square44x44Logo.altform-lightunplated_targetsize-{size}.png")
