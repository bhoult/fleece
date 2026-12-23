#!/usr/bin/env python3
"""Bakes the interface's font, assets/ui-font.bin: Lato Medium and Bold
(Copyright (c) 2010-2015 Lukasz Dziedzic, SIL Open Font License 1.1) as
coverage bitmaps of ASCII 32-126 and a middle dot (stored as 127), at the
pixel sizes src/hud.rs picks from.

    tools/ui_font.py [directory with Lato-Medium.ttf and Lato-Bold.ttf]

Layout, little-endian: u8 faces; each face: u8 pixel size, u8 bold, then 96
glyphs of (u16 advance in 1/64 px, i8 left, i8 top above the baseline, u8 w,
u8 h, u32 offset of its w x h bytes), then after every face the bytes."""
import struct
import sys
from PIL import Image, ImageDraw, ImageFont

SIZES = [11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 27, 30, 33, 36, 40, 46, 52, 60]
src = sys.argv[1] if len(sys.argv) > 1 else "/usr/share/fonts/truetype/lato"
heads, bits = [], bytearray()
for px in SIZES:
    for bold, name in ((0, "Lato-Medium.ttf"), (1, "Lato-Bold.ttf")):
        font = ImageFont.truetype(f"{src}/{name}", px)
        big = ImageFont.truetype(f"{src}/{name}", px * 16)  # unhinted advances
        head = struct.pack("<BB", px, bold)
        for code in range(32, 128):
            ch = "\u00b7" if code == 127 else chr(code)
            pad, base = 8, 2 * px
            im = Image.new("L", (px * 2 + 2 * pad, px * 3), 0)
            ImageDraw.Draw(im).text((pad, base), ch, fill=255, font=font, anchor="ls")
            x0, y0, x1, y1 = im.getbbox() or (pad, base, pad, base)
            head += struct.pack("<HbbBBI", round(big.getlength(ch) * 4), x0 - pad, base - y0, x1 - x0, y1 - y0, len(bits))
            bits += im.crop((x0, y0, x1, y1)).tobytes()
        heads.append(head)
out = "assets/ui-font.bin"
data = struct.pack("<B", len(heads)) + b"".join(heads) + bytes(bits)
open(out, "wb").write(data)
print(out, len(data), "bytes")
