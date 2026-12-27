#!/usr/bin/python3
"""Handle the two icon conversion commands issued by NSH 0.11 on Linux."""

import sys
from pathlib import Path

from PIL import Image

match [Path(sys.argv[0]).name, *sys.argv[1:]]:
    case ["sips", "-s", "format", "png", "-z", h, w, src, "--out", dst]:
        with Image.open(src) as image:
            image.resize((int(w), int(h)), Image.Resampling.LANCZOS).save(dst)
    case ["iconutil", "-c", "icns", iconset, "-o", dst]:
        sizes = []
        for png in Path(iconset).glob("*.png"):
            with Image.open(png) as icon:
                sizes.append(icon.copy())
        with Image.open(Path(iconset) / "icon_512x512@2x.png") as image:
            image.save(dst, format="ICNS", append_images=sizes)
    case _:
        sys.exit(f"Unsupported NSH icon command: {sys.argv}")
