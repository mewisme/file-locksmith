"""Side-by-side of two screenshots (left = reference, right = ours) plus a pixel diff metric.

usage: python tests/visual/compare.py ref.png ours.png out.png [height]
"""
import sys
from PIL import Image, ImageChops

ref, ours, out = sys.argv[1:4]
h = int(sys.argv[4]) if len(sys.argv) > 4 else 520
a = Image.open(ref).convert("RGB").crop((0, 0, 666, h))
b = Image.open(ours).convert("RGB").crop((0, 0, 666, h))
c = Image.new("RGB", (1340, h), (255, 0, 255))
c.paste(a, (0, 0)); c.paste(b, (674, 0)); c.save(out)
# Compare the content area only (skip the title bar, which carries our own icon).
box = (0, 40, 666, h)
d = ImageChops.difference(a.crop(box), b.crop(box)).convert("L")
px = list(d.getdata())
big = sum(1 for v in px if v > 24)
print(f"pixels differing by >24 levels: {big} of {len(px)} ({100.0*big/len(px):.2f}%)")
