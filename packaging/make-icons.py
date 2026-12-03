"""Generates icon.ico and the MSIX tile images from assets/icon.png (run: python packaging/make-icons.py)."""
from pathlib import Path
from PIL import Image

root = Path(__file__).resolve().parent.parent
src = Image.open(root / "assets" / "icon.png").convert("RGBA")
# Trim the transparent/white margin so the glyph fills the icon.
bbox = src.getchannel("A").getbbox()
if bbox:
    src = src.crop(bbox)
side = max(src.size)
sq = Image.new("RGBA", (side, side), (0, 0, 0, 0))
sq.paste(src, ((side - src.width) // 2, (side - src.height) // 2))

sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
out = root / "packaging" / "assets"
out.mkdir(parents=True, exist_ok=True)
sq.save(out / "icon.ico", sizes=[(s, s) for s in sizes])
for name, s in [("Square44x44Logo.png", 44), ("Square150x150Logo.png", 150), ("StoreLogo.png", 50), ("icon-256.png", 256)]:
    sq.resize((s, s), Image.LANCZOS).save(out / name)
print("ok")
