"""Pack printable ASCII glyphs from Gerty's CC0 typeface using LNbits' Pillow."""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

root = Path(__file__).resolve().parents[1]
font = ImageFont.truetype(root / "assets/PixelOperator.ttf", 16)
glyphs = bytearray()
for n in range(32, 127):
    glyph = Image.new("1", (16, 16))
    ImageDraw.Draw(glyph).text((0, 0), chr(n), font=font, fill=1)
    glyphs.append(round(font.getlength(chr(n))))
    glyphs.extend(glyph.tobytes())
(root / "assets/font.bin").write_bytes(glyphs)
