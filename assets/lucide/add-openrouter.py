"""Adds OpenRouter's mark (openrouter.svg, from Simple Icons, CC0) to lucide-subset.ttf as U+E900."""
import re, sys
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path
from fontTools.ttLib import TTFont

# (Lucide's own boxes are kept: measured again, every icon would move by part of a pixel)
font = TTFont("lucide-subset.ttf", recalcBBoxes=False)
em = font["head"].unitsPerEm
like = font["hmtx"][font.getBestCmap()[0xE154]]
glyphs = TTGlyphPen(None)
# the SVG's 24 units as the font's em square, y up, where lucide's own icons stand
scale, up = em / 24, font["hhea"].ascent
pen = TransformPen(Cu2QuPen(glyphs, 1.0, reverse_direction=True), (scale, 0, 0, -scale, 0, up))
parse_path(re.search(r' d="([^"]+)"', open("openrouter.svg").read()).group(1), pen)
name = "openrouter"
font.setGlyphOrder(font.getGlyphOrder() + [name])
font["glyf"][name] = glyphs.glyph()
font["glyf"][name].recalcBounds(font["glyf"])
font["hmtx"][name] = (like[0], 0)
for table in font["cmap"].tables:
    if table.isUnicode():
        table.cmap[0xE900] = name
font.save("lucide-subset.ttf")
