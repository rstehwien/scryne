#!/usr/bin/env python3
"""Export the Windows ICO from the checked-in 1024 px RGBA PNG.

Requires Pillow: python3 -m pip install Pillow
Run from any directory. mac-bundle.sh builds ICNS using Apple's native tools.
"""

from pathlib import Path

from PIL import Image


def main():
    icons = Path(__file__).resolve().parents[1] / "assets" / "icons" / "app"
    with Image.open(icons / "scryne.png") as image:
        if image.size != (1024, 1024) or image.mode != "RGBA":
            raise SystemExit("scryne.png must be a 1024 x 1024 RGBA image")
        image.save(
            icons / "scryne.ico",
            sizes=[(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)],
        )


if __name__ == "__main__":
    main()
