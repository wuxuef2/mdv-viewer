"""Check the icon: verify the ICO container parses, and lay every size out at real pixel size.

Top row on light, bottom row on dark, both at actual size; below that, 16px and 32px at 8x.
"""

from pathlib import Path

from PIL import Image

OUT = Path(__file__).resolve().parent
full = Image.open(OUT / "icon-512.png").convert("RGBA")
small = Image.open(OUT / "icon-512.png").convert("RGBA")  # placeholder; redrawn compact below
import importlib.util

spec = importlib.util.spec_from_file_location("mk", OUT / "make_icon.py")
mk = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mk)
small = mk.render(compact=True)

# 1) Is the container valid? Let Pillow parse the hand-assembled ICO
ico = Image.open(OUT / "icon.ico")
sizes_in_ico = sorted(ico.ico.sizes()) if hasattr(ico, "ico") else ico.info.get("sizes", [])
print("ICO frames:", sizes_in_ico)

sizes = [16, 24, 32, 48, 64, 128]
pad = 14
row_w = pad + sum(s + pad for s in sizes)
row_h = max(sizes) + pad * 2
zoom_h = 32 * 8 + pad

sheet = Image.new("RGB", (max(row_w, 32 * 8 * 2 + pad * 3), row_h * 2 + zoom_h + pad), (238, 238, 240))


def art(size: int) -> Image.Image:
    """Pick the artwork for a size, following the same tiering as the ICO."""
    src = small if size <= 32 else full
    return src.resize((size, size), Image.LANCZOS)


x = pad
for s in sizes:
    tile = art(s)
    sheet.paste(tile, (x, pad + (max(sizes) - s) // 2), tile)
    x += s + pad

dark_y = row_h
sheet.paste(Image.new("RGB", (sheet.width, row_h), (0x16, 0x18, 0x1D)), (0, dark_y))
x = pad
for s in sizes:
    tile = art(s)
    sheet.paste(tile, (x, dark_y + pad + (max(sizes) - s) // 2), tile)
    x += s + pad

zoom_y = row_h * 2 + pad
x = pad
for s in (16, 32):
    big = art(s).resize((s * 8, s * 8), Image.NEAREST)
    if x + big.width <= sheet.width:
        sheet.paste(big, (x, zoom_y), big)
    x += big.width + pad

sheet.save(OUT / "icon-sizes.png")
print("saved", OUT / "icon-sizes.png", sheet.size)
