#!/usr/bin/env python3
"""Draw the icon for the extension, the website and the Windows app.

Needs cairosvg and Pillow: uv run --with cairosvg --with pillow scripts/generate-icons.py
"""
import io
from pathlib import Path

import cairosvg
from PIL import Image

HERE = Path(__file__).parent
ROOT = HERE.parent


def draw(size):
    source = HERE / ("icon-small.svg" if size <= 32 else "icon.svg")
    return cairosvg.svg2png(url=str(source), output_width=size, output_height=size)


for size in (16, 48, 128):
    (ROOT / f"public/icons/icon-{size}.png").write_bytes(draw(size))
(ROOT / "docs/logo.png").write_bytes(draw(128))

# Windows picks the size it needs: 16 to 32 in the tray and the title bar, more on the desktop.
images = [Image.open(io.BytesIO(draw(size))) for size in (16, 20, 24, 32, 48, 64, 256)]
images[-1].save(
    ROOT / "app/assets/wiqaya.ico",
    sizes=[image.size for image in images],
    append_images=images[:-1],
)
