#!/usr/bin/env python3
"""Writes the PDF collection and index.json, which says what each file must look like.

    python3 tests/corpus/generate.py            # rewrite the files
    python3 tests/corpus/generate.py --check    # only tell whether they would change

Needs fontTools, Pillow and cryptography, plus the Liberation, DejaVu and Droid fonts (all free to
embed). The result is committed, so the tests need none of this.

Marks are points of the page as a person sees it: from the top left corner, y down, in points,
with the colour expected there. They are worked out by hand here, never read back from a renderer.
"""
import io
import json
import math
import random
import struct
import sys
import zlib
from pathlib import Path

from pdfkit import Aes256, Pdf, Rc4, linearized, num, nums, update

HERE = Path(__file__).parent
MM = 72 / 25.4
A4 = (595.28, 841.89)
RED, GREEN, BLUE, BLACK, WHITE = "d01010", "10a010", "1020d0", "000000", "ffffff"
FILES, INDEX = {}, []


def keep(group, name, about, data, count=0, pages=(), **more):
    assert name not in FILES, name
    FILES[name] = data
    INDEX.append({"file": name, "group": group, "about": about, "count": count, "pages": list(pages), **more})


def rgb(colour):
    return nums(*(round(int(colour[i:i + 2], 16) / 255, 4) for i in (0, 2, 4)))


def rect(x, y, w, h, colour):
    return f"{rgb(colour)} rg {nums(x, y, w, h)} re f\n"


def stamp(w, h, corners=True, edges=True):
    """A letter F in the middle and a colour in three corners: every turn and mirror shows."""
    small = min(w, h)
    size = small * 0.5 if small < 100 else min(small * 0.35, 400)
    u = size / 5
    x, y = w / 2 - 1.5 * u, h / 2 + 2.5 * u
    out = rect(x - u / 2, y - 5.5 * u, 4 * u, 6 * u, WHITE)
    out += rect(x, y - 5 * u, u, 5 * u, BLACK) + rect(x, y - u, 3 * u, u, BLACK) + rect(x, y - 3 * u, 2 * u, u, BLACK)
    marks = [[x + a * u, h - y + b * u, c] for a, b, c in
             [(.5, .5, BLACK), (2.5, .5, BLACK), (.5, 4.5, BLACK), (1.5, 2.5, BLACK), (2.5, 2.5, WHITE), (2.5, 4.5, WHITE), (1.5, 1.5, WHITE)]]
    if corners:
        s = max(3, min(small / 12, 40))
        for cx, cy, colour in ((s, s, RED), (w - s, s, GREEN), (s, h - s, BLUE)):
            out += rect(cx - s / 2, h - cy - s / 2, s, s, colour)
            marks.append([cx, cy, colour])
            if edges and s >= 12:
                # Just inside and just outside: a page moved by a millimetre or shrunk by 1% shows.
                for d, there in ((s / 2 - 1.5, colour), (s / 2 + 1.5, WHITE)):
                    marks += [[cx + d * (1 if cx > w / 2 else -1), cy, there], [cx, cy + d * (1 if cy > h / 2 else -1), there]]
        marks.append([w - s, h - s, WHITE])
    return out, marks


class Page:
    """Content is drawn as seen, from the bottom left of the visible page; `turn` is what /Rotate must undo."""

    def __init__(self, w, h, body="", res="", marks=(), turn=0, origin=(0, 0), boxes=None, extra=None, corners=True, edges=True, mark=True, screen=None):
        drawn, own = stamp(w, h, corners, edges) if mark else ("", [])
        self.w, self.h, self.res, self.marks, self.screen = w, h, res, own + list(marks), screen
        pw, ph = (h, w) if turn % 180 else (w, h)
        ox, oy = origin
        matrix = {0: (1, 0, 0, 1, ox, oy), 90: (0, 1, -1, 0, ox + pw, oy), 180: (-1, 0, 0, -1, ox + pw, oy + ph), 270: (0, -1, 1, 0, ox, oy + ph)}[turn % 360]
        self.data = f"q {nums(*matrix)} cm\n{body}{drawn}Q\n"
        self.boxes = f"/MediaBox[{nums(ox, oy, ox + pw, oy + ph)}]" if boxes is None else boxes
        self.extra = (f"/Rotate {turn}" if turn else "") if extra is None else extra

    def put(self, pdf, pack=True, extra="", at=None):
        content = pdf.stream(self.data, pack=pack)
        return pdf.add(f"<</Type/Page/Parent 2 0 R{self.boxes}{self.extra}{extra}/Resources<<{self.res}>>/Contents {content} 0 R>>", at)

    def expected(self, n=0):
        fixed = lambda marks: [[round(m[0], 2), round(m[1], 2), *m[2:]] for m in marks]
        out = {"page": n, "size": [round(self.w, 4), round(self.h, 4)], "marks": fixed(self.marks)}
        if self.screen is not None:
            out["screen"] = fixed(self.screen)
        return out


def simple(group, name, about, *pages, version="1.7", catalog="", pdf=None, save=None, **more):
    pdf = pdf or Pdf(version)
    pdf.catalog = catalog
    pdf.finish([p.put(pdf) for p in pages])
    keep(group, name, about, (save or Pdf.save)(pdf), len(pages), [p.expected(i) for i, p in enumerate(pages)], **more)


def cell(i, w=A4[0], h=A4[1]):
    """Sixteen places on an A4 page that the letter F leaves free: x, y, width, height from the bottom left."""
    return 62 + 122 * (i % 4), h - (160 if i < 4 else 265 if i < 8 else 665 if i < 12 else 770), 106, 90


def middle(i):
    x, y, w, h = cell(i)
    return x + w / 2, A4[1] - y - h / 2


# ---------------------------------------------------------------- page sizes

def sizes():
    def one(name, about, w, h, **more):
        simple("size", name, about, Page(w, h), **more)
    one("size-a3", "A3, twice the paper: too big at 100%", 841.89, 1190.55)
    one("size-a4", "A4 to the hundredth of a point", *A4)
    one("size-a5", "A5 on A4 paper", 419.53, 595.28)
    one("size-a6", "A6 on A4 paper", 297.64, 419.53)
    one("size-letter", "US Letter: wider and shorter than A4", 612, 792)
    one("size-legal", "US Legal: longer than A4", 612, 1008)
    one("size-card", "business card, 90 x 55 mm", 90 * MM, 55 * MM)
    one("size-receipt", "till receipt, 80 x 600 mm", 80 * MM, 600 * MM)
    one("size-receipt-3m", "till receipt three metres long: over cairo's picture limit when enlarged", 80 * MM, 3000 * MM)
    one("size-tiny", "label of 12 x 8 mm", 12 * MM, 8 * MM)
    one("size-a0", "A0 poster", 2383.94, 3370.39)
    one("size-5m", "14400 x 14400 points, the largest page older programs accept", 14400, 14400)
    one("size-a4-rounded", "A4 as most programs round it, 595 x 842", 595, 842)
    one("size-a4-less", "A4 short by 1 and 2 points", 594, 840)
    one("size-a4-more", "A4 with 1 and 2 points too many", 596, 844)
    one("size-square", "square page: neither upright nor lying", 400, 400)
    one("size-nearly-square", "wider than tall by less than half a point", 400.3, 400)
    simple("size", "size-mixed", "six pages of different size and orientation in one file",
           Page(*A4), Page(A4[1], A4[0]), Page(297.64, 419.53), Page(612, 792, turn=90), Page(90 * MM, 55 * MM), Page(841.89, 1190.55, turn=270))


# ---------------------------------------------------------------- orientation

def orientation():
    w, h = A4
    simple("turn", "turn-landscape", "lying down by its size", Page(h, w))
    for turn in (90, 180, 270):
        simple("turn", f"turn-rotate-{turn}", f"/Rotate {turn}", Page(*((h, w) if turn % 180 else (w, h)), turn=turn))
    simple("turn", "turn-rotate-90-upright", "lying MediaBox that /Rotate 90 stands up", Page(w, h, turn=90))
    simple("turn", "turn-rotate-negative", "/Rotate -90, the same as 270", Page(h, w, turn=270, extra="/Rotate -90"))
    simple("turn", "turn-rotate-450", "/Rotate 450, the same as 90", Page(h, w, turn=90, extra="/Rotate 450"))

    pdf = Pdf()
    pages = [Page(h, w, turn=90, extra=""), Page(w, h, extra="/Rotate 0"), Page(w, h, turn=180, extra="")]
    branch = pdf.reserve()
    at = [p.put(pdf) for p in pages]
    pdf.objects[at[2]] = (pdf.objects[at[2]][0].replace("/Parent 2 0 R", f"/Parent {branch} 0 R"), None)
    pdf.add(f"<</Type/Pages/Parent 2 0 R/Count 1/Kids[{at[2]} 0 R]/Rotate 180>>", branch)
    pdf.add(f"<</Type/Pages/Count 3/Kids[{at[0]} 0 R {at[1]} 0 R {branch} 0 R]/Rotate 90>>", 2)
    pdf.finish(at)
    keep("turn", "turn-inherited", "/Rotate set on the page tree: inherited, cancelled by the page, replaced by a branch", pdf.save(), 3, [p.expected(i) for i, p in enumerate(pages)])

    inner, marks = stamp(h, w)
    # The lying drawing, turned a quarter clockwise inside an upright page, without /Rotate.
    body = f"q {nums(0, -1, 1, 0, 0, h)} cm\n{inner}Q\n"
    simple("turn", "turn-sideways-content", "upright page whose content lies on its side: must stay as it is",
           Page(w, h, body, mark=False, marks=[[w - y, x, c] for x, y, c in marks]))


# ---------------------------------------------------------------- boxes

def boxes():
    w, h = A4
    simple("box", "box-offset", "MediaBox that starts at 100,200", Page(w, h, origin=(100, 200)))
    simple("box", "box-negative", "MediaBox around the origin, half of it negative", Page(w, h, origin=(-w / 2, -h / 2)))
    simple("box", "box-negative-rotated", "negative origin together with /Rotate 90", Page(h, w, origin=(-300, -50), turn=90))
    simple("box", "box-reversed", "MediaBox corners in the wrong order", Page(w, h, boxes=f"/MediaBox[{nums(w, h, 0, 0)}]"))
    around = rect(-200, -200, 1500, 1500, "ff00ff")
    white = lambda w, h: around + rect(0, 0, w, h, WHITE)
    simple("box", "box-crop", "CropBox smaller than MediaBox; magenta outside it must never show",
           Page(420, 595, white(420, 595), origin=(80, 120), boxes=f"/MediaBox[0 0 {nums(w, h)}]/CropBox[80 120 500 715]"))
    simple("box", "box-crop-rotated", "CropBox off centre together with /Rotate 270",
           Page(595, 420, white(595, 420), turn=270, origin=(80, 120), boxes=f"/MediaBox[0 0 {nums(w, h)}]/CropBox[80 120 500 715]"))
    simple("box", "box-crop-overlap", "CropBox that sticks out of the MediaBox: only the common part is the page",
           Page(395, 642, white(395, 642), origin=(200, 200), boxes="/MediaBox[0 0 595 842]/CropBox[200 200 700 900]"))
    simple("box", "box-crop-beyond", "CropBox that sticks out and is also larger than the MediaBox: still only the common part",
           Page(395, 642, white(395, 642), origin=(200, 200), boxes="/MediaBox[0 0 595 842]/CropBox[200 200 900 1200]"))
    page = Page(420, 595, white(420, 595), origin=(80, 120), boxes="")
    pdf = Pdf()
    pdf.tree = f"/MediaBox[0 0 {nums(w, h)}]/CropBox[80 120 500 715]"
    pdf.finish([page.put(pdf)])
    keep("box", "box-inherited", "MediaBox and CropBox inherited from the page tree", pdf.save(), 1, [page.expected()])

    tw, th, bleed, out = 90 * MM, 55 * MM, 3 * MM, 8 * MM
    body = rect(out - bleed, out - bleed, tw + 2 * bleed, th + 2 * bleed, "ffd050") + "0 G 0.25 w "
    for x in (out, out + tw):
        body += f"{nums(x, 0)} m {nums(x, out - bleed - 2)} l {nums(x, th + 2 * out)} m {nums(x, th + out + bleed + 2)} l "
    for y in (out, out + th):
        body += f"{nums(0, y)} m {nums(out - bleed - 2, y)} l {nums(tw + 2 * out, y)} m {nums(tw + out + bleed + 2, y)} l "
    media, trim = nums(0, 0, tw + 2 * out, th + 2 * out), nums(out, out, out + tw, out + th)
    simple("box", "box-bleed-trim", "business card with bleed, TrimBox and crop marks: all of the sheet prints, not only the trim",
           Page(tw + 2 * out, th + 2 * out, body + "S\n", corners=False, marks=[[out - bleed + 2, out + 20, "ffd050"], [out + tw + bleed - 2, out + th - 20, "ffd050"], [5, 8 * MM + 6, WHITE]],
                boxes=f"/MediaBox[{media}]/BleedBox[{nums(out - bleed, out - bleed, out + tw + bleed, out + th + bleed)}]/TrimBox[{trim}]/ArtBox[{trim}]"))
    half = Page(w / 2, h / 2)
    half.extra = "/UserUnit 2"
    turned = Page(h / 1.5, w / 1.5, white(h / 1.5, w / 1.5), turn=90, origin=(50, 40), boxes=f"/MediaBox[0 0 700 800]/CropBox[{nums(50, 40, 50 + w / 1.5, 40 + h / 1.5)}]", extra="/Rotate 90/UserUnit 1.5")
    full = Page(w, h)
    pdf = Pdf()
    pdf.finish([half.put(pdf), turned.put(pdf)])
    half.w, half.h, half.marks = w, h, [[x * 2, y * 2, c] for x, y, c in half.marks]
    turned.w, turned.h, turned.marks = h, w, [[x * 1.5, y * 1.5, c] for x, y, c in turned.marks]
    assert full.w == half.w
    keep("box", "box-user-unit", "UserUnit 2 on a page whose numbers say A5, and 1.5 on a cropped, turned one: both are A4", pdf.save(), 2, [half.expected(), turned.expected(1)])


# ---------------------------------------------------------------- content

def words(x, y, size, text, font="F"):
    text = text.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")
    return f"BT /{font} {size} Tf 0 g {nums(x, y)} Td ({text}) Tj ET\n"


def lines(top, count, text, size=10, font="F", x=62):
    return "".join(words(x, A4[1] - top - 14 * i, size, text, font) for i in range(count))


STANDARD = "/Font<</F<</Type/Font/Subtype/Type1/BaseFont/{}/Encoding/WinAnsiEncoding>>>>"


def embed(pdf, path, text, number=-1):
    """A subset with only the letters of `text`, and a function that writes a line with it."""
    from fontTools import subset
    from fontTools.ttLib import TTFont
    font = TTFont(path, fontNumber=number, recalcTimestamp=False)
    options = subset.Options(hinting=False, layout_features=[], notdef_outline=True, name_IDs=[], glyph_names=False)
    options.drop_tables += ["GSUB", "GPOS", "GDEF", "kern", "FFTM", "DSIG", "meta"]
    cut = subset.Subsetter(options)
    cut.populate(text=text)
    cut.subset(font)
    data = io.BytesIO()
    font.save(data)
    cmap, order, unit = font.getBestCmap(), font.getGlyphOrder(), 1000 / font["head"].unitsPerEm
    file = pdf.stream(data.getvalue(), f"/Length1 {len(data.getvalue())}")
    widths = " ".join(num(round(font["hmtx"][g][0] * unit)) for g in order)
    head, name = font["head"], "ABCDEF+" + Path(path).stem
    box = nums(*(round(v * unit) for v in (head.xMin, head.yMin, head.xMax, head.yMax)))
    descriptor = pdf.add(f"<</Type/FontDescriptor/FontName/{name}/Flags 4/FontBBox[{box}]/ItalicAngle 0/Ascent 900/Descent -200/CapHeight 700/StemV 80/FontFile2 {file} 0 R>>")
    low = pdf.add(f"<</Type/Font/Subtype/CIDFontType2/BaseFont/{name}/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>/CIDToGIDMap/Identity/FontDescriptor {descriptor} 0 R/W[0[{widths}]]>>")
    pairs = "\n".join(f"<{order.index(g):04x}> <{c:04x}>" for c, g in sorted(cmap.items()))
    codes = pdf.stream(f"/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /U def /CMapType 2 def\n1 begincodespacerange <0000> <ffff> endcodespacerange\n{len(cmap)} beginbfchar\n{pairs}\nendbfchar endcmap end end")
    top = pdf.add(f"<</Type/Font/Subtype/Type0/BaseFont/{name}/Encoding/Identity-H/DescendantFonts[{low} 0 R]/ToUnicode {codes} 0 R>>")

    def write(x, y, size, line, right=False):
        width = sum(font["hmtx"][cmap[ord(c)]][0] for c in line) * unit * size / 1000
        code = "".join(f"{order.index(cmap[ord(c)]):04x}" for c in line)
        return f"BT /E {size} Tf 0 g {nums(x - width if right else x, y)} Td <{code}> Tj ET\n"
    return f"/Font<</E {top} 0 R>>", write


LIBERATION = "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Regular.ttf"
DEJAVU = "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf"
DROID = "/usr/share/fonts/google-droid-sans-fonts/"


def text():
    w, h = A4
    line = "Pagamento no caixa ou pelo aplicativo, 0123456789, R$ 1.234,56."
    simple("text", "text-standard", "text in a standard font that is not in the file", Page(w, h, lines(80, 14, line) + lines(580, 14, line), STANDARD.format("Helvetica")), version="1.4")
    accents = "Ação, coração, pinguim às três: ÁÉÍÓÚ ãõ ç Ç ü ñ § ª º “aspas” – €"
    byte = lambda s: "".join(f"\\{b:03o}" if b > 126 else chr(b) for b in s.encode("cp1252"))
    raw = "".join(f"BT /F 11 Tf 0 g 62 {num(h - y)} Td ({byte(accents)}) Tj ET\n" for y in range(80, 260, 16))
    simple("text", "text-accents", "accented Portuguese in a standard font", Page(w, h, raw, STANDARD.format("Times-Roman")))
    simple("text", "text-missing-font", "names a font that is neither in the file nor on any computer", Page(w, h, lines(80, 12, line), "/Font<</F<</Type/Font/Subtype/TrueType/BaseFont/PidufNowhere-Bold/Encoding/WinAnsiEncoding>>>>"), substitute=True)

    def embedded(name, about, path, sample, right=False, size=20):
        pdf = Pdf()
        res, write = embed(pdf, path, "".join(sample))
        body = "".join(write(w - 62 if right else 62, h - 90 - 26 * i, size, s, right) for i, s in enumerate(sample))
        simple("text", name, about, Page(w, h, body, res), pdf=pdf)
    embedded("text-subset", "accented Portuguese with an embedded subset (Liberation Sans)", LIBERATION, [accents, "Folha de teste nº 7: ÂÊÔ âêô àèì", line], size=13)
    embedded("text-hebrew", "Hebrew, right to left, embedded subset (Droid Sans Hebrew)", DROID + "DroidSansHebrew-Regular.ttf", ["שלום עולם"[::-1], "עמוד בדיקה"[::-1]], True, 26)
    embedded("text-arabic", "Arabic in joined forms, right to left, embedded subset (DejaVu Sans)", DEJAVU, ["\ufee1\ufefc\ufeb4\ufedf\u0627", "\ufe8e\ufe92\ufea3\ufeae\ufee3"], True, 30)
    embedded("text-cjk", "Chinese and Japanese, embedded subset (Droid Sans Fallback)", DROID + "DroidSansFallbackFull.ttf", ["打印预览必须与纸张一致", "印刷プレビューは紙と同じ"], size=26)
    japanese = "/Font<</F<</Type/Font/Subtype/Type0/BaseFont/KozMinPro-Regular/Encoding/UniJIS-UTF16-H/DescendantFonts[<</Type/Font/Subtype/CIDFontType0/BaseFont/KozMinPro-Regular/CIDSystemInfo<</Registry(Adobe)/Ordering(Japan1)/Supplement 4>>/DW 1000>>]>>>>"
    raw = f"BT /F 26 Tf 0 g 62 {num(h - 100)} Td <{'印刷物の確認'.encode('utf-16-be').hex()}> Tj ET\n"
    simple("text", "text-cjk-missing", "Japanese that relies on a font of the computer", Page(w, h, raw, japanese), substitute=True)

    pdf = Pdf()
    glyphs = [pdf.stream(f"1000 0 0 0 1000 1000 d1 {shape} f") for shape in ("0 0 1000 1000 re", "0 0 m 1000 0 l 500 1000 l h", "0 0 450 1000 re 550 0 450 1000 re")]
    kind3 = pdf.add(f"<</Type/Font/Subtype/Type3/FontBBox[0 0 1000 1000]/FontMatrix[0.001 0 0 0.001 0 0]/FirstChar 97/LastChar 99/Widths[1000 1000 1000]/Encoding<</Differences[97/a/b/c]>>/CharProcs<</a {glyphs[0]} 0 R/b {glyphs[1]} 0 R/c {glyphs[2]} 0 R>>/Resources<<>>>>")
    body = f"BT {rgb(BLUE)} rg /F 40 Tf 62 {num(h - 140)} Td (abcabc) Tj ET\n"
    simple("text", "text-type3", "Type 3 font: letters drawn by the file itself", Page(w, h, body, f"/Font<</F {kind3} 0 R>>", marks=[[82, 120, BLUE], [122, 135, BLUE], [142, 105, WHITE], [162, 120, WHITE]]), pdf=pdf)
    body = "q BT /F 90 Tf 7 Tr 62 700 Td (CORTE) Tj ET " + "".join(rect(62 + 20 * i, 690, 10, 90, RED) for i in range(20)) + "Q\n"
    body += f"BT /F 60 Tf 1 Tr 0.3 w 62 160 Td (Contorno) Tj ET BT /F 40 Tf 3 Tr 62 100 Td (Oculto) Tj ET\n"
    simple("text", "text-modes", "text as a clip, outlined, and invisible as in scanned pages with OCR", Page(w, h, body, STANDARD.format("Helvetica-Bold"), marks=[[100, h - 113, WHITE]]))
    turned = "".join(f"BT /F 14 Tf 0 g {nums(math.cos(a), math.sin(a), -math.sin(a), math.cos(a), 300 + 150 * math.cos(a), 420 + 150 * math.sin(a))} Tm (giro {k * 30}) Tj ET\n" for k in range(12) for a in [math.radians(k * 30)])
    simple("text", "text-turned", "words at twelve angles", Page(w, h, turned, STANDARD.format("Courier")))


def vectors():
    w, h = A4
    body = "".join(f"{nums(.2 + i % 3 * .3, .3, .8 - i % 4 * .2)} RG {num(.5 + i % 5)} w {nums(62 + i * 12, h - 80)} m {nums(100 + i * 9, h - 200, 40 + i * 14, h - 120, 62 + i * 12, h - 250)} c S\n" for i in range(38))
    body += "".join(f"q {i} J {i} j 14 w 0.2 0.5 0.3 RG {nums(80 + 160 * i, 100)} m {nums(130 + 160 * i, 220)} l {nums(180 + 160 * i, 100)} l S Q\n" for i in range(3))
    body += "[12 4 2 4] 3 d 2 w 0 G 62 70 m 530 70 l S [] 0 d\n0.8 0.2 0.2 rg 62 240 m 162 240 l 82 180 l 112 280 l 142 180 l h f*\n"
    simple("art", "art-vector", "curves, joins, caps, dashes and an even-odd star", Page(w, h, body, marks=[[112, h - 235, WHITE]]))
    body = "".join(f"{width} w 0 G {nums(62, h - 70 - 9 * i)} m {nums(530, h - 70 - 9 * i)} l {nums(62 + 24 * i, 230)} m {nums(62 + 24 * i, 70)} l S\n" for i, width in enumerate([0, .05, .1, .15, .2, .25, .3, .4, .5, .75, 1, 0, .1, .25, .5, 1, 0, .1, .25, .5]))
    simple("art", "art-hairlines", "lines from zero to one point wide", Page(w, h, body))

    ramp = "/Function<</FunctionType 2/Domain[0 1]/C0[1 0 0]/C1[0 0 1]/N 1>>/Extend[true true]"
    wide = lambda i: (62, cell(i)[1], 472, 90)
    pdf = Pdf()
    calc = pdf.stream("{ 0.5 }", "/FunctionType 4/Domain[0 1 0 1]/Range[0 1 0 1 0 1]")
    mesh = b"".join(struct.pack(">BHH3B", 0, px, py, *c) for px, py, c in [(0, 0, (255, 0, 0)), (65535, 0, (0, 255, 0)), (32768, 65535, (0, 0, 255))])
    tri = pdf.stream(mesh, f"/ShadingType 4/ColorSpace/DeviceRGB/BitsPerCoordinate 16/BitsPerComponent 8/BitsPerFlag 8/Decode[62 534 {nums(wide(12)[1], wide(12)[1] + 90)} 0 1 0 1 0 1]")
    res = f"/Shading<</A<</ShadingType 2/ColorSpace/DeviceRGB/Coords[62 0 534 0]{ramp}>>/R<</ShadingType 3/ColorSpace/DeviceRGB/Coords[298 {num(wide(4)[1] + 45)} 0 298 {num(wide(4)[1] + 45)} 200]{ramp}>>"
    res += f"/X<</ShadingType 1/ColorSpace/DeviceRGB/Domain[0 1 0 1]/Matrix[472 0 0 90 62 {num(wide(8)[1])}]/Function {calc} 0 R>>/M {tri} 0 R>>"
    body = "".join(f"q {nums(*wide(i))} re W n /{n} sh Q\n" for n, i in (("A", 0), ("R", 4), ("X", 8), ("M", 12)))
    mid = lambda i: h - wide(i)[1] - 45
    simple("art", "art-gradients", "axial, radial, computed and triangle-mesh gradients",
           Page(w, h, body, res, marks=[[66, mid(0), "fd0002", 30], [530, mid(0), "0200fd", 30], [298, mid(0), "800080", 30], [298, mid(4), "ff0000", 30], [498, mid(4), "0000ff", 30], [62 + 236, mid(8), "7f7f80", 90]]), pdf=pdf)

    pdf = Pdf()
    # Steps of 18 and 36 points are whole pixels at 100 dpi, where some programs round them.
    tile = pdf.stream(rect(0, 0, 18, 18, RED) + rect(18, 18, 18, 18, BLUE), "/Type/Pattern/PatternType 1/PaintType 1/TilingType 1/BBox[0 0 36 36]/XStep 36/YStep 36/Resources<<>>/Matrix[1 0 0 1 62 580]")
    bare = pdf.stream("0 0 9 18 re f", "/Type/Pattern/PatternType 1/PaintType 2/TilingType 1/BBox[0 0 18 18]/XStep 18/YStep 18/Resources<<>>/Matrix[1 0 0 1 62 0]")
    res = f"/Pattern<</C {tile} 0 R/U {bare} 0 R>>/ColorSpace<</S[/Pattern/DeviceRGB]>>"
    body = f"/Pattern cs /C scn 62 580 468 160 re f\n/S cs {rgb(GREEN)} /U scn 62 100 468 144 re f\n"
    spots = [(71, 589, RED), (89, 607, BLUE), (89, 589, WHITE), (503, 589, RED), (521, 589, WHITE), (503, 730, RED), (521, 715, BLUE), (66, 150, GREEN), (75, 150, WHITE), (516, 150, GREEN), (525, 150, WHITE)]
    simple("art", "art-patterns", "tiling patterns, coloured and uncoloured", Page(w, h, body, res, marks=[[x, h - y, c] for x, y, c in spots]), pdf=pdf)

    pdf = Pdf()
    group = "/Type/XObject/Subtype/Form/BBox[0 0 595 842]/Group<</S/Transparency/CS/DeviceGray>>"
    fade = pdf.stream("/Sh sh", group + "/Resources<</Shading<</Sh<</ShadingType 2/ColorSpace/DeviceGray/Coords[62 0 534 0]/Function<</FunctionType 2/Domain[0 1]/C0[1]/C1[0]/N 1>>/Extend[true true]>>>>>>")
    both = pdf.stream(rect(62, 100, 100, 100, RED) + rect(112, 130, 100, 100, BLUE), group.replace("DeviceGray", "DeviceRGB/I true/K false") + "/Resources<<>>")
    res = f"/ExtGState<</Fade<</SMask<</S/Luminosity/G {fade} 0 R>>>>/Half<</ca 0.5/CA 0.5>>>>/XObject<</Both {both} 0 R>>"
    body = "q /Fade gs " + rect(62, 580, 472, 160, BLUE) + "Q\nq /Half gs /Both Do " + rect(300, 100, 100, 100, RED) + rect(350, 130, 100, 100, BLUE) + "Q\n"
    simple("art", "art-transparency", "soft mask that fades out, see-through group and shapes",
           Page(w, h, body, res, marks=[[66, h - 660, "1222d0", 30], [530, h - 660, "fdfdff", 30], [298, h - 660, "888fe7", 30], [80, h - 110, "e88888", 12], [140, h - 180, "888fe8", 12], [370, h - 180, "7c54ac", 12]]), pdf=pdf, version="1.4")

    modes = "Normal Multiply Screen Overlay Darken Lighten ColorDodge ColorBurn HardLight SoftLight Difference Exclusion Hue Saturation Color Luminosity".split()
    a, b = (0.8, 0.6, 0.2), (0.2, 0.5, 0.9)
    formula = {"Normal": lambda x, y: y, "Multiply": lambda x, y: x * y, "Screen": lambda x, y: x + y - x * y, "Darken": min, "Lighten": max, "Difference": lambda x, y: abs(x - y), "Exclusion": lambda x, y: x + y - 2 * x * y}
    body, marks = "", []
    for i, mode in enumerate(modes):
        x, y, cw, ch = cell(i)
        body += f"{nums(*a)} rg {nums(x, y, cw, ch)} re f q /{mode} gs {nums(*b)} rg {nums(x + 20, y + 20, cw - 40, ch - 40)} re f Q\n"
        if mode in formula:
            marks.append([*middle(i), "".join(f"{round(255 * formula[mode](p, q)):02x}" for p, q in zip(a, b)), 8])
    simple("art", "art-blend-modes", "all sixteen blend modes", Page(w, h, body, "/ExtGState<<" + "".join(f"/{m}<</BM/{m}>>" for m in modes) + ">>", marks=marks))

    pdf = Pdf()
    on, off, paper, glass = (pdf.add(f"<</Type/OCG/Name({n}){u}>>") for n, u in (("Shown", ""), ("Hidden", ""), ("Print", "/Usage<</Print<</PrintState/ON>>/View<</ViewState/OFF>>>>"), ("Screen", "/Usage<</Print<</PrintState/OFF>>/View<</ViewState/ON>>>>")))
    names = {"On": on, "Off": off, "Paper": paper, "Glass": glass}
    body = "".join(f"/OC /{n} BDC {rect(*cell(i), c)}EMC\n" for i, (n, c) in enumerate(zip(names, (GREEN, RED, BLUE, RED))))
    every = " ".join(f"{n} 0 R" for n in names.values())
    catalog = f"/OCProperties<</OCGs[{every}]/D<</Order[{every}]/OFF[{off} 0 R]/AS[<</Event/Print/Category[/Print]/OCGs[{paper} 0 R {glass} 0 R]>><</Event/View/Category[/View]/OCGs[{paper} 0 R {glass} 0 R]>>]>>>>"
    shows = lambda *c: [[*middle(i), v] for i, v in enumerate(c)]
    simple("art", "art-layers", "a visible and a hidden layer, one only for paper and one only for the screen",
           Page(w, h, body, "/Properties<<" + "".join(f"/{k} {v} 0 R" for k, v in names.items()) + ">>", marks=shows(GREEN, WHITE, BLUE, WHITE), screen=shows(GREEN, WHITE, WHITE, RED)), pdf=pdf, catalog=catalog)

    simple("art", "art-edge-to-edge", "colour up to all four edges: the margins cut it", Page(w, h, rect(0, 0, w, h, "80b0e0"), corners=False, marks=[[20, 20, "80b0e0"], [w - 20, h - 20, "80b0e0"], [w / 2, 20, "80b0e0"]]))
    simple("art", "art-white-on-white", "white shapes and text on white: nothing to see but the F", Page(w, h, rect(62, 600, 472, 150, WHITE) + "1 g BT /F 40 Tf 62 120 Td (invisivel) Tj ET\n", STANDARD.format("Helvetica"), marks=[[200, 150, WHITE]], corners=False))
    simple("art", "art-blank", "blank pages around a drawn one", Page(w, h, mark=False, marks=[[300, 400, WHITE]]), Page(w, h), Page(h, w, mark=False, marks=[[400, 300, WHITE]]), version="1.3")

    spaces = "/ColorSpace<</Spot[/Separation/PidufOrange/DeviceRGB<</FunctionType 2/Domain[0 1]/C0[1 1 1]/C1[1 0.5 0]/N 1>>]/L[/Lab<</WhitePoint[0.9505 1 1.089]/Range[-128 127 -128 127]>>]/G[/CalGray<</WhitePoint[0.9505 1 1.089]/Gamma 2.2>>]>>"
    fills = [("/Spot cs 1 scn", "ff8000", 6), ("/Spot cs 0.5 scn", "ffc080", 6), ("1 0 0 0 k", "00a0e8", 70), ("0 1 0 0 k", "e8108a", 70), ("0 0 1 0 k", "fff000", 70), ("0 0 0 1 k", "202020", 45), ("0 0 0 0.5 k", "909090", 30), ("0.5 g", "808080", 6),
             ("/L cs 60 0 0 scn", "919191", 16), ("/L cs 50 60 40 scn", "cc353a", 40), ("/G cs 0.5 scn", "808080", 24)]
    body = "".join(f"{how} {nums(*cell(i))} re f\n" for i, (how, _, _) in enumerate(fills))
    simple("art", "art-colour-spaces", "spot, CMYK, Lab, grey and calibrated colours", Page(w, h, body, spaces, marks=[[*middle(i), c, t] for i, (_, c, t) in enumerate(fills)]))


def quarters(w, h, a, b, c, d):
    """Pixels in four colours: top left, top right, bottom left, bottom right."""
    return b"".join(bytes(((a if x < w // 2 else b) if y < h // 2 else (c if x < w // 2 else d))[k] for x in range(w) for k in range(len(a))) for y in range(h))


FOUR = [bytes.fromhex(c) for c in (RED, GREEN, BLUE, "e0c020")]


def images():
    from PIL import Image
    w, h = A4

    def shown(i, colours, tolerance=12):
        x, y, cw, ch = cell(i)
        return [[x + cw * fx, h - y - ch * (1 - fy), c, tolerance] for (fx, fy), c in zip(((.25, .25), (.75, .25), (.25, .75), (.75, .75)), colours)]
    at = lambda i: "q " + nums(cell(i)[2], 0, 0, cell(i)[3], cell(i)[0], cell(i)[1]) + " cm"
    four = [RED, GREEN, BLUE, "e0c020"]
    pdf = Pdf()
    picture = lambda data, space, bpc=8, size=(32, 32), extra="", pack=True: pdf.stream(data, f"/Type/XObject/Subtype/Image/Width {size[0]}/Height {size[1]}/ColorSpace{space}/BitsPerComponent {bpc}{extra}", pack)
    grey = quarters(32, 32, b"\x00", b"\x55", b"\xaa", b"\xf0")
    cmyk = quarters(32, 32, bytes([0, 255, 255, 0]), bytes([255, 0, 255, 0]), bytes([255, 255, 0, 0]), bytes([0, 0, 0, 255]))
    palette = quarters(32, 32, b"\x00", b"\x01", b"\x02", b"\x03")
    one = quarters(32, 32, b"\x00", b"\x01", b"\x01", b"\x00")
    one = bytes(int("".join(map(str, one[i:i + 8])), 2) for i in range(0, 1024, 8))
    deep = quarters(32, 32, *(bytes(b for v in c for b in (v, v)) for c in FOUR))
    mask = pdf.stream(quarters(32, 32, b"\xff", b"\x80", b"\x00", b"\xff"), "/Type/XObject/Subtype/Image/Width 32/Height 32/ColorSpace/DeviceGray/BitsPerComponent 8")
    table = "".join(four)
    colour = quarters(32, 32, *FOUR)
    greys, cmyks = ["000000", "555555", "aaaaaa", "f0f0f0"], [("e02020", 60), ("10a050", 60), ("303090", 60), ("202020", 45)]
    items = [
        (picture(colour, "/DeviceRGB"), shown(0, four)),
        (picture(grey, "/DeviceGray"), shown(1, greys)),
        (picture(cmyk, "/DeviceCMYK"), [m[:3] + [t] for m, (_, t) in zip(shown(2, [c for c, _ in cmyks]), cmyks)]),
        (picture(palette, f"[/Indexed/DeviceRGB 3<{table}>]"), shown(3, four)),
        (picture(one, "/DeviceGray", 1), shown(4, [BLACK, WHITE, WHITE, BLACK])),
        (picture(one, "/DeviceGray", 1, extra="/Decode[1 0]"), shown(5, [WHITE, BLACK, BLACK, WHITE])),
        (picture(colour, "/DeviceRGB", extra=f"/SMask {mask} 0 R"), shown(6, [RED, "87cf87", WHITE, "e0c020"])),
        (picture(colour, "/DeviceRGB", extra="/Mask[0 40 10 50 190 220]"), shown(7, [RED, GREEN, WHITE, "e0c020"])),
        (picture(deep, "/DeviceRGB", 16), shown(8, four)),
        (picture(bytes((a << 4) | b for a, b in zip(*[iter(quarters(32, 32, b"\x00", b"\x05", b"\x0a", b"\x0f"))] * 2)), "/DeviceGray", 4), shown(9, ["000000", "555555", "aaaaaa", WHITE])),
    ]
    body = "".join(f"{at(i)} /I{i} Do Q\n" for i in range(len(items)))
    # A picture mask painted in blue, then the same picture mirrored and turned by its matrix.
    stencil = pdf.stream(one, "/Type/XObject/Subtype/Image/Width 32/Height 32/ImageMask true/BitsPerComponent 1")
    body += f"{rgb(BLUE)} rg {at(10)} /S Do Q\n"
    x, y, cw, ch = cell(11)
    body += f"q {nums(-cw, 0, 0, ch, x + cw, y)} cm /I0 Do Q\n"
    x, y, cw, ch = cell(12)
    body += f"q {nums(0, ch, cw, 0, x, y)} cm /I0 Do Q\n"
    body += f"{at(13)} BI /W 2 /H 2 /CS /RGB /BPC 8 /F /AHx ID {table}> EI Q\n"
    marks = [m for _, ms in items for m in ms] + shown(10, [BLUE, WHITE, WHITE, BLUE]) + shown(11, [GREEN, RED, "e0c020", BLUE]) + shown(13, four, 60)
    # Matrix 0 h w 0: the picture's right goes up and its top goes right.
    marks += shown(12, ["e0c020", GREEN, BLUE, RED])
    res = "/XObject<<" + "".join(f"/I{i} {n} 0 R" for i, (n, _) in enumerate(items)) + f"/S {stencil} 0 R>>"
    simple("image", "image-kinds", "RGB, grey, CMYK, indexed, 1, 4 and 16 bit, masks, mirrored, turned and inline pictures", Page(w, h, body, res, marks=marks), pdf=pdf)

    pdf = Pdf()
    wide = Image.frombytes("RGB", (96, 96), quarters(96, 96, *FOUR))

    def coded(image, **how):
        out = io.BytesIO()
        image.save(out, **how)
        return out.getvalue()
    inks = Image.frombytes("CMYK", (96, 96), quarters(96, 96, bytes([0, 255, 255, 0]), bytes([255, 0, 255, 0]), bytes([255, 255, 0, 0]), bytes([0, 0, 0, 255])))
    bilevel = Image.frombytes("L", (96, 96), quarters(96, 96, b"\0", b"\xff", b"\xff", b"\0")).convert("1")
    g4 = fax(bilevel)
    segment = lambda n, kind, data: n.to_bytes(4, "big") + bytes([kind, 0, 1]) + len(data).to_bytes(4, "big") + data
    size = (96).to_bytes(4, "big") * 2
    jbig2 = segment(0, 48, size + bytes(8) + b"\0\0\0") + segment(1, 38, size + bytes(8) + b"\0" + b"\x01" + g4)
    items = [
        (picture(coded(wide, format="JPEG", quality=90), "/DeviceRGB", size=(96, 96), extra="/Filter/DCTDecode", pack=False), shown(0, four)),
        (picture(coded(wide, format="JPEG", quality=90, progressive=True), "/DeviceRGB", size=(96, 96), extra="/Filter/DCTDecode", pack=False), shown(1, four)),
        (picture(coded(wide.convert("L"), format="JPEG", quality=90), "/DeviceGray", size=(96, 96), extra="/Filter/DCTDecode", pack=False), shown(2, ["494949", "656565", "303030", "b7b7b7"])),
        (picture(coded(inks, format="JPEG", quality=90), "/DeviceCMYK", size=(96, 96), extra="/Decode[1 0 1 0 1 0 1 0]/Filter/DCTDecode", pack=False), [m[:3] + [t] for m, (_, t) in zip(shown(3, [c for c, _ in cmyks]), cmyks)]),
        (picture(coded(wide, format="JPEG2000"), "/DeviceRGB", size=(96, 96), extra="/Filter/JPXDecode", pack=False), shown(4, four)),
        (picture(coded(wide, format="JPEG2000", irreversible=True, quality_layers=[20]), "/DeviceRGB", size=(96, 96), extra="/Filter/JPXDecode", pack=False), shown(5, four, 30)),
        (picture(jbig2, "/DeviceGray", 1, (96, 96), "/Filter/JBIG2Decode", False), shown(6, [BLACK, WHITE, WHITE, BLACK])),
        (picture(g4, "/DeviceGray", 1, (96, 96), "/Filter/CCITTFaxDecode/DecodeParms<</K -1/Columns 96/Rows 96>>", False), shown(7, [BLACK, WHITE, WHITE, BLACK])),
        (picture(lzw(colour), "/DeviceRGB", extra="/Filter/LZWDecode", pack=False), shown(8, four)),
        (picture(run_length(colour), "/DeviceRGB", extra="/Filter/RunLengthDecode", pack=False), shown(9, four)),
        (picture(ascii85(colour), "/DeviceRGB", extra="/Filter/ASCII85Decode", pack=False), shown(10, four)),
    ]
    body = "".join(f"{at(i)} /I{i} Do Q\n" for i in range(len(items)))
    simple("image", "image-codecs", "JPEG (plain, progressive, grey, CMYK), JPEG 2000, JBIG2, fax, LZW, run length and ASCII 85",
           Page(w, h, body, "/XObject<<" + "".join(f"/I{i} {n} 0 R" for i, (n, _) in enumerate(items)) + ">>", marks=[m for _, ms in items for m in ms]), pdf=pdf)

    side, code = 57, random.Random(7)
    dots = [[code.random() < .5 for _ in range(side)] for _ in range(side)]
    for ox, oy in ((0, 0), (side - 7, 0), (0, side - 7)):
        for a in range(-1, 8):
            for b in range(-1, 8):
                if 0 <= ox + a < side and 0 <= oy + b < side:
                    dots[oy + b][ox + a] = max(abs(a - 3), abs(b - 3)) in (0, 1, 3)
    step, marks, body = 1.7, [], "0 g\n"
    for bx, by in ((62, 80), (420, 80), (62, 640), (420, 640)):
        for r in range(side):
            for c in range(side):
                if dots[r][c]:
                    body += f"{nums(round(bx + c * step, 2), round(h - by - (r + 1) * step, 2))} {step} {step} re\n"
    body += "f\n"
    for c, r in ((3, 3), (side - 4, 3), (3, side - 4)):
        marks += [[62 + (c + .5) * step, 80 + (r + .5) * step, BLACK], [62 + (c + 2.5) * step, 80 + (r + .5) * step, "808080", 128]]
    raw = b"".join(int("".join("0" if d else "1" for d in row).ljust(64, "1"), 2).to_bytes(8, "big") for row in dots)
    pdf = Pdf()
    small = pdf.stream(raw, f"/Type/XObject/Subtype/Image/Width {side}/Height {side}/ColorSpace/DeviceGray/BitsPerComponent 1")
    body += "".join(f"q 48 0 0 48 {nums(x, h - y - 48)} cm /Q Do Q\n" for x, y in ((250, 80), (250, 700)))
    marks += [[250 + 3.5 * 48 / side, 80 + 3.5 * 48 / side, BLACK, 60]]
    simple("image", "image-dense-codes", "square codes like QR, as shapes at 0.6 mm a dot and as pictures at 0.3 mm", Page(w, h, body, f"/XObject<</Q {small} 0 R>>", marks=marks), pdf=pdf)

    from PIL import ImageDraw, ImageFont
    sw, sh = 1654, 2339
    scan = Image.new("1", (sw, sh), 1)
    draw = ImageDraw.Draw(scan)
    font = ImageFont.truetype(LIBERATION, 34)
    for i in range(44):
        draw.text((180 + i % 3, 180 + i * 46), "Documento de teste digitalizado, linha %02d, valor 1.234,56" % (i + 1), 0, font)
    draw.rectangle((40, 40, 140, 140), 0)
    pdf = Pdf()
    data = fax(scan)
    page = pdf.stream(data, f"/Type/XObject/Subtype/Image/Width {sw}/Height {sh}/ColorSpace/DeviceGray/BitsPerComponent 1/Filter/CCITTFaxDecode/DecodeParms<</K -1/Columns {sw}/Rows {sh}>>", False)
    k = w / sw
    simple("image", "image-scan", "scanned page: one black and white picture at 200 dpi over the whole page",
           Page(w, h, f"q {nums(w, 0, 0, h, 0, 0)} cm /P Do Q\n", f"/XObject<</P {page} 0 R>>", corners=False, marks=[[90 * k, 90 * k, BLACK], [w - 90 * k, 90 * k, WHITE], [90 * k, h - 90 * k, WHITE]]), pdf=pdf)
    pdf = Pdf()
    tone = Image.linear_gradient("L").resize((620, 877))
    tone.paste(0, (20, 20, 80, 80))
    page = pdf.stream(coded(tone.rotate(90, expand=True), format="JPEG", quality=60, dpi=(75, 75)), "/Type/XObject/Subtype/Image/Width 877/Height 620/ColorSpace/DeviceGray/BitsPerComponent 8/Filter/DCTDecode", False)
    # Phones save the picture lying down and stand it up with /Rotate.
    body = f"q {nums(0, -h, w, 0, 0, h)} cm /P Do Q\n"
    simple("image", "image-scan-rotated", "photo-like scan stored lying down and stood up by /Rotate 90, dark to the edges",
           Page(w, h, body, f"/XObject<</P {page} 0 R>>", turn=90, corners=False, marks=[[48, 48, BLACK, 40], [w - 48, 48, "0e0e0e", 24], [w - 48, h - 48, "f1f1f1", 24], [300, 90, "1b1b1b", 24]]), pdf=pdf)

    pdf = Pdf()
    grain = random.Random(3)
    view = Image.frombytes("RGB", (131, 90), bytes(grain.randrange(256) for _ in range(131 * 90 * 3)))
    view = Image.composite(view, Image.frombytes("RGB", (131, 90), quarters(131, 90, *FOUR)), Image.new("L", view.size, 40))
    items = [picture(coded(view, format="JPEG", quality=88, **how), "/DeviceRGB", size=(131, 90), extra="/Filter/DCTDecode", pack=False)
             for how in ({"subsampling": 2}, {"subsampling": 1, "restart_marker_blocks": 3}, {"subsampling": 0, "optimize": True})]
    data = zlib.compress(coded(view, format="JPEG", quality=88), 9)
    items.append(picture(data, "/DeviceRGB", size=(131, 90), extra="/Filter[/FlateDecode/DCTDecode]", pack=False))
    body = "".join(f"{at(i)} /I{i} Do Q\n" for i in range(len(items)))
    simple("image", "image-photos", "whole JPEGs with fewer colours than pixels, restart marks, codes of their own, and packed twice",
           Page(w, h, body, "/XObject<<" + "".join(f"/I{i} {n} 0 R" for i, n in enumerate(items)) + ">>", marks=[m for i in range(len(items)) for m in shown(i, four, 70)]), pdf=pdf)


def fax(image):
    """CCITT group 4 data of a black and white picture, black first."""
    from PIL import Image
    out = io.BytesIO()
    # libtiff codes a zero bit as white, so the picture goes in inverted.
    Image.eval(image.convert("L"), lambda v: 255 - v).convert("1", dither=0).save(out, "TIFF", compression="group4", tiffinfo={278: image.height})
    tiff = Image.open(out)
    start, size = tiff.tag_v2[273][0], tiff.tag_v2[279][0]
    return out.getvalue()[start:start + size]


def lzw(data):
    codes, word, text = {bytes([i]): i for i in range(256)}, b"", ""
    put = lambda v: f"{v:0{max(9, (len(codes) + 2).bit_length())}b}"
    text += f"{256:09b}"
    for b in data:
        more = word + bytes([b])
        if more in codes:
            word = more
            continue
        text += put(codes[word])
        codes[more] = len(codes) + 2
        word = bytes([b])
    assert len(codes) < 3800, "a longer picture needs clear codes"
    text += put(codes[word])
    codes[b"end"] = 0
    text += put(257)
    text += "0" * (-len(text) % 8)
    return bytes(int(text[i:i + 8], 2) for i in range(0, len(text), 8))


def run_length(data):
    out, i = bytearray(), 0
    while i < len(data):
        part = data[i:i + 128]
        out += bytes([len(part) - 1]) + part
        i += 128
    return bytes(out) + b"\x80"


def ascii85(data):
    import base64
    return base64.a85encode(data) + b"~>"


# ---------------------------------------------------------------- structure

def structure():
    w, h = A4
    form = lambda pdf, body, cw, ch, res="": pdf.stream(body, f"/Type/XObject/Subtype/Form/BBox[0 0 {nums(cw, ch)}]/Resources<<{res}>>")
    helv = "/Font<</Helv<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>"

    pdf = Pdf()
    box = lambda i, cw=None, ch=None: nums(cell(i)[0], cell(i)[1], cell(i)[0] + (cw or cell(i)[2]), cell(i)[1] + (ch or cell(i)[3]))
    filled = form(pdf, rect(0, 0, 106, 90, "e0e8ff") + "/Tx BMC BT /Helv 14 Tf 0 g 6 40 Td (Maria 123) Tj ET EMC", 106, 90, helv)
    yes, no = form(pdf, rect(0, 0, 106, 90, GREEN), 106, 90), form(pdf, rect(0, 0, 106, 90, "e0e0e0"), 106, 90)
    fields = [f"/FT/Tx/T(nome)/V(Maria 123)/DA(/Helv 14 Tf 0 g)/AP<</N {filled} 0 R>>"]
    fields += [f"/FT/Btn/T({n})/V/{v}/AS/{v}/AP<</N<</Yes {yes} 0 R/Off {no} 0 R>>>>" for n, v in (("sim", "Yes"), ("nao", "Off"))]
    at = [pdf.add(f"<</Type/Annot/Subtype/Widget/F 4/Rect[{box(i)}]{f}>>") for i, f in enumerate(fields)]
    at.append(pdf.add(f"<</Type/Annot/Subtype/Widget/Rect[{box(3)}]/FT/Btn/Ff 65536/T(enviar)/AP<</N {yes} 0 R>>>>"))
    refs = " ".join(f"{n} 0 R" for n in at)
    colours = lambda last: [[cell(0)[0] + 90, h - cell(0)[1] - 10, "e0e8ff"], [*middle(1), GREEN], [*middle(2), "e0e0e0"], [*middle(3), last]]
    page = Page(w, h, marks=colours(WHITE), screen=colours(GREEN), extra=f"/Annots[{refs}]")
    simple("structure", "form-fields", "text field, ticked and empty boxes, and a button that must not print", page, pdf=pdf, catalog=f"/AcroForm<</Fields[{refs}]/DR<<{helv}>>/DA(/Helv 0 Tf 0 g)>>")

    pdf = Pdf()
    field = pdf.add(f"<</Type/Annot/Subtype/Widget/F 4/Rect[{box(0, 472, 40)}]/FT/Tx/T(nome)/V(MMMMMMMM)/DA(/Helv 30 Tf 0 g)/MK<</BG[0.8 0.9 0.8]>>>>")
    simple("structure", "form-no-appearance", "filled field without a drawing of its own: the reader has to make one",
           Page(w, h, extra=f"/Annots[{field} 0 R]", marks=[[500, h - cell(0)[1] - 20, "cce6cc"]]), pdf=pdf, catalog=f"/AcroForm<</NeedAppearances true/Fields[{field} 0 R]/DR<<{helv}>>/DA(/Helv 0 Tf 0 g)>>")

    pdf = Pdf()
    drawn = [form(pdf, rect(0, 0, 106, 90, c), 106, 90) for c in (GREEN, RED, BLUE)]
    kinds = [("/F 4", 0), ("/F 0", 1), ("/F 36", 2), ("/F 6", 1), ("/F 2", 1)]
    at = [pdf.add(f"<</Type/Annot/Subtype/Stamp/Rect[{box(i)}]{f}/AP<</N {drawn[a]} 0 R>>>>") for i, (f, a) in enumerate(kinds)]
    x, y, cw, ch = cell(5)
    quad = nums(x, y + ch, x + cw, y + ch, x, y, x + cw, y)
    marker = form(pdf, "/M gs " + rect(0, 0, 106, 90, "ffff00"), 106, 90, "/ExtGState<</M<</BM/Multiply>>>>")
    at.append(pdf.add(f"<</Type/Annot/Subtype/Highlight/F 4/Rect[{box(5)}]/QuadPoints[{quad}]/C[1 1 0]/AP<</N {marker} 0 R>>>>"))
    at.append(pdf.add(f"<</Type/Annot/Subtype/Link/F 4/Border[0 0 0]/Rect[{box(6)}]/A<</S/URI/URI(https://example.org)>>>>"))
    at.append(pdf.add(f"<</Type/Annot/Subtype/Square/F 4/Rect[{box(7)}]/C[0 0 0]/IC[0.0627 0.1255 0.8157]/BS<</W 2>>>>"))
    shows = lambda *c: [[*middle(i), v] for i, v in enumerate(c)]
    simple("structure", "annotations", "notes that print, that stay on screen, that only print, and hidden ones; highlight, link and square",
           Page(w, h, marks=shows(GREEN, WHITE, BLUE, WHITE, WHITE, "ffff00", WHITE, BLUE), screen=shows(GREEN, RED, WHITE, WHITE, WHITE, "ffff00", WHITE, BLUE), extra="/Annots[" + " ".join(f"{n} 0 R" for n in at) + "]"), pdf=pdf)

    locked = lambda lock: lambda pdf: pdf.save(lock)
    simple("structure", "locked-aes256", "needs a password to open, AES 256 (PDF 2.0)", Page(w, h), version="2.0", save=locked(Aes256("abrir", "dono")), password="abrir")
    simple("structure", "locked-rc4", "needs a password to open, RC4 128", Page(w, h), version="1.4", save=locked(Rc4("abrir", "dono")), password="abrir")
    simple("structure", "locked-owner", "opens without a password; the owner forbade changes and printing", Page(w, h), version="1.4", save=locked(Rc4("", "dono")))
    simple("structure", "packed-objects", "object streams and a cross reference stream", Page(w, h), Page(h, w), version="1.5", save=Pdf.save_packed)
    simple("structure", "version-1.3", "PDF 1.3", Page(w, h), version="1.3")
    simple("structure", "version-2.0", "PDF 2.0", Page(w, h), version="2.0")

    pdf = Pdf("1.4")
    pages, own = [Page(w, h), Page(h, w), Page(419.53, 595.28)], []
    at = []
    for p in pages:
        start = pdf.next
        at.append(p.put(pdf))
        own.append([at[-1], start])
    pdf.finish(at)
    keep("structure", "linearized", "arranged for reading from the web, first page in front", linearized(pdf, at, own), 3, [p.expected(i) for i, p in enumerate(pages)])

    pdf = Pdf("1.4")
    old = Page(w, h, rect(0, 0, w, h, "ff00ff"))
    at = old.put(pdf)
    pdf.finish([at])
    first = pdf.save()
    new, extra = Page(w, h, corners=True), Page(h, w)
    size = pdf.next
    text, data = pdf.objects[at - 1]
    data = zlib.compress(new.data.encode(), 9)
    second = update(first, {at - 1: ("/Filter/FlateDecode", data)}, size)
    more = {size: ("", extra.data.encode()), size + 1: (f"<</Type/Page/Parent 2 0 R{extra.boxes}/Resources<<>>/Contents {size} 0 R>>", None), 2: (f"<</Type/Pages/Count 2/Kids[{at} 0 R {size + 1} 0 R]>>", None)}
    keep("structure", "saved-on-top", "saved twice on top of itself: the page was redrawn, then one was added", update(second, more, size + 2), 2, [new.expected(0), extra.expected(1)])

    many = []
    for n in range(240):
        lying = n % 7 == 3
        pw, ph = (h, w) if lying else (w, h)
        bar = [(n >> b) & 1 for b in range(8)]
        spot = [[pw / 2 - 80 + 20 * b + 10, 70, BLACK if v else "c0c0c0"] for b, v in enumerate(bar)]
        many.append(Page(pw, ph, "".join(rect(x - 10, ph - 80, 20, 20, c) for x, _, c in spot), marks=spot))
    pdf = Pdf("1.5")
    pdf.finish([p.put(pdf) for p in many])
    keep("structure", "pages-240", "240 pages, some lying, each with its number as a bar code", pdf.save_packed(), 240, [many[n].expected(n) for n in (0, 1, 3, 10, 127, 128, 200, 239)])

    pdf = Pdf()
    wild = random.Random(3)
    curve = "".join(f"{nums(*(round(wild.random(), 2) for _ in range(3)))} RG {nums(*(wild.randrange(0, 200) for _ in range(2)))} m {nums(*(wild.randrange(0, 200) for _ in range(6)))} c S\n" for _ in range(400))
    knot = pdf.stream("2 w\n" + curve, "/Type/XObject/Subtype/Form/BBox[0 0 200 200]/Resources<<>>")
    body = "".join(f"q {nums(.5, 0, 0, .5, 22 + 50 * (i % 10), 60 + 48 * (i // 10))} cm /K Do Q\n" for i in range(0, 140, 5))
    simple("structure", "heavy-page", "one page with 11200 curves", Page(w, h, body, f"/XObject<</K {knot} 0 R>>", edges=False), pdf=pdf, slow=True)

    pdf = Pdf()
    page = Page(w, h)
    at, node, depth = page.put(pdf), 2, 200
    for i in range(depth):
        child = at if i == depth - 1 else pdf.reserve()
        pdf.add(f"<</Type/Pages/Count 1/Kids[{child} 0 R]{'' if node == 2 else f'/Parent {above} 0 R'}>>", node)
        above, node = node, child
    pdf.objects[at] = (pdf.objects[at][0].replace("/Parent 2 0 R", f"/Parent {above} 0 R"), None)
    pdf.finish([at])
    keep("structure", "deep-page-tree", "page at the end of 200 nested branches", pdf.save(), 1, [page.expected()])
    untidy = Page(w, h, "1 2 3 q Q h n EMC 7 0 0 rg /Parte BMC\n")
    simple("structure", "untidy", "mistakes that change nothing on the page: numbers left over, marks never opened or closed, a nameless layer, a wrong page count and links to nowhere", untidy,
           catalog="/OCProperties<</OCGs 5/D 7>>/MarkInfo 3/StructTreeRoot 4/Outlines 9 0 R/OpenAction[99 0 R/Fit]")

    good = Pdf("1.4")
    good.finish([Page(w, h).put(good)])
    keep("structure", "junk-around", "text before the header and after the end, as mail programs leave", b"X-Mail: piduf\r\n\r\n" + good.save() + b"\r\n--end--\r\n" * 3, 1, [Page(w, h).expected()])


# ---------------------------------------------------------------- broken

def broken():
    """`expect` is "error" when the file must be refused, "repaired" when it must still come out right,
    "either" when both are fine, and "warn" when it opens but must not print without a warning, which
    `why` names. In no case may a page come out wrong without a word."""
    from PIL import Image
    w, h = A4
    tail = "".join(rect(62, 60 + i * 2, 400, 1, "808080") for i in range(60))
    page = Page(w, h, tail)

    def make(change=None, page=page, pack=False):
        pdf = Pdf("1.4")
        at = page.put(pdf, pack)
        pdf.finish([at])
        if change:
            change(pdf, at)
        return pdf.save()
    whole = make()

    def bad(name, about, data, expect="error", page=page, **more):
        keep("broken", name, about, data, 1, [] if expect in ("error", "warn") else [page.expected()], expect=expect, **more)
    bad("broken-empty", "no bytes at all", b"")
    bad("broken-not-pdf", "plain text named .pdf", b"Lista de compras\n- leite\n- pao\n" * 20)
    bad("broken-html", "web page saved as .pdf, as failed downloads are", b"<!DOCTYPE html><html><body><h1>404 Not Found</h1></body></html>\n")
    bad("broken-header-only", "header and nothing else", b"%PDF-1.7\n")
    bad("broken-cut-early", "download cut before the first page", whole[:60])
    cut = make(page=Page(w, h, tail * 8))
    bad("broken-cut-content", "download cut in the middle of the drawing: half of the page is gone", cut[:len(cut) * 6 // 10])
    pdf = Pdf("1.4")
    pdf.finish([page.put(pdf, False) for _ in range(6)])
    six = pdf.save()
    keep("broken", "broken-cut-pages", "six pages, cut after the third", six[:len(six) // 2], 6, [], expect="error")
    bad("broken-xref", "every offset in the cross reference table is wrong", whole.replace(b"0000000", b"0000777"), "repaired")
    bad("broken-no-xref", "cross reference table and trailer missing", whole[:whole.rindex(b"xref\n0")], "either")
    bad("broken-startxref", "startxref points past the end", whole.replace(b"startxref\n", b"startxref\n99"), "repaired")
    bad("broken-xref-loop", "cross reference table that names itself as the previous one", whole.replace(b"/Root", b"/Prev %d/Root" % whole.rindex(b"xref\n0")), "either")

    def boxed(box):
        return make(page=Page(w, h, boxes=f"/MediaBox[{box}]"))
    bad("broken-zero-size", "page of 0 x 0 points", boxed("0 0 0 0"), "warn", why="size")
    bad("broken-zero-height", "page without height", boxed("0 0 595 0"))
    bad("broken-no-size", "page that does not say its size", make(page=Page(w, h, boxes="")), "warn", why="size")
    bad("broken-huge-size", "page of a billion points", boxed("0 0 1000000000 1000000000"))
    bad("broken-size-overflow", "page size beyond any number", boxed("0 0 " + "9" * 60 + " " + "9" * 60))
    bad("broken-size-text", "page size made of words", boxed("/a /b /c /d"), "warn", why="size")

    def lose(pdf, at):
        del pdf.objects[at]
    bad("broken-missing-page", "page tree points to a page that is not there", make(lose))

    def wrong_count(pdf, at):
        pdf.objects[2] = (pdf.objects[2][0].replace("/Count 1", "/Count 5"), None)
    keep("broken", "broken-page-count", "page tree says five pages and holds one", make(wrong_count), 1, [page.expected()], expect="either")

    def lose_content(pdf, at):
        del pdf.objects[at - 1]
    bad("broken-missing-content", "page whose drawing is not there: it would print blank", make(lose_content), "warn", why="damaged")

    def garbage(pdf, at):
        pdf.objects[at - 1] = ("/Filter/FlateDecode", bytes(random.Random(1).randrange(256) for _ in range(400)))
    bad("broken-content-garbage", "page whose compressed drawing is noise: it would print blank", make(garbage), "warn", why="damaged")

    def lose_image(pdf, at):
        text, data = pdf.objects[at]
        pdf.objects[at] = (text.replace("/Resources<<", "/Resources<</XObject<</P 90 0 R>>"), None)
        text, data = pdf.objects[at - 1]
        pdf.objects[at - 1] = (text, data + b"q 400 0 0 100 62 640 cm /P Do Q\n")
    bad("broken-missing-image", "page that uses a picture that is not there: a hole on the paper", make(lose_image), "warn", why="damaged")

    def warn(name, about, change=None, content="", why="damaged", **more):
        """Opens, but nobody may print it without having read what is wrong."""
        shown = Page(w, h, tail + content, **more)
        keep("broken", name, about, make(change, shown), 1, [], expect="warn", why=why)

    def with_picture(extra, data):
        def change(pdf, at):
            text, _ = pdf.objects[at]
            number = pdf.stream(data, "/Type/XObject/Subtype/Image/Width 600/Height 400/ColorSpace/DeviceRGB/BitsPerComponent 8" + extra, False)
            pdf.objects[at] = (text.replace("/Resources<<", f"/Resources<</XObject<</P {number} 0 R>>"), None)
        return change
    noise = bytes(random.Random(2).randrange(256) for _ in range(600 * 400 * 3 // 40)) * 40
    packed = zlib.compress(noise, 9)
    place = "q 450 0 0 100 62 640 cm /P Do Q\n"
    warn("broken-cut-picture", "picture cut halfway: its lower half is missing", with_picture("/Filter/FlateDecode", packed[:len(packed) // 2]), place)
    shot = io.BytesIO()
    Image.frombytes("RGB", (600, 400), noise).save(shot, format="JPEG", quality=60)
    shot = shot.getvalue()
    warn("broken-cut-photo", "photo (JPEG) cut halfway: its lower half is missing", with_picture("/Filter/DCTDecode", shot[:len(shot) // 2]), place)

    warn("broken-photo-no-end", "photo that lacks only its end mark: Poppler loses the last rows", with_picture("/Filter/DCTDecode", shot[:-2]), place)
    half = zlib.compress(shot[:len(shot) // 2], 9)
    warn("broken-cut-photo-packed", "the same photo packed once more", with_picture("/Filter[/FlateDecode/DCTDecode]", half), place)
    shot = io.BytesIO()
    Image.frombytes("RGB", (600, 400), noise).save(shot, format="JPEG", quality=60, progressive=True)
    shot = shot.getvalue()
    warn("broken-cut-photo-fine", "photo that comes in finer and finer steps (progressive JPEG), cut near its end", with_picture("/Filter/DCTDecode", shot[:len(shot) * 9 // 10]), place)

    def cut_drawing(pdf, at):
        text, data = pdf.objects[at - 1]
        packed = zlib.compress(data + b"0 0 1 rg 62 640 400 100 re f\n" * 300, 9)
        pdf.objects[at - 1] = ("/Filter/FlateDecode", packed[:-60])
    warn("broken-cut-drawing", "compressed drawing cut near its end", cut_drawing)
    warn("broken-missing-font", "words in a font that is not in the file: they disappear", None, words(62, 700, 30, "sumiu", "Z"))
    warn("broken-missing-form", "a stamp that is not there", None, "/Carimbo Do\n")
    warn("broken-numbers", "a rectangle without one of its four numbers", None, "0 0 1 rg 62 640 400 re f\n")

    def cycle(pdf, at):
        pdf.objects[2] = (f"<</Type/Pages/Count 2/Kids[2 0 R {at} 0 R]>>", None)
    keep("broken", "broken-tree-loop", "page tree that contains itself", make(cycle), 1, [page.expected()], expect="either")

    def nested(pdf, at):
        pdf.objects[at] = (pdf.objects[at][0].replace("/Resources<<", "/Resources<</Deep " + "[" * 50000 + "]" * 50000), None)
    bad("broken-deep-arrays", "50000 arrays inside each other", make(nested), "either")

    def itself(pdf, at):
        me = pdf.stream(rect(62, 600, 100, 100, GREEN) + "/Me Do", f"/Type/XObject/Subtype/Form/BBox[0 0 595 842]/Resources<</XObject<</Me {pdf.next} 0 R>>>>")
        pdf.objects[at] = (pdf.objects[at][0].replace("/Resources<<", f"/Resources<</XObject<</Me {me} 0 R>>"), None)
        text, data = pdf.objects[at - 1]
        pdf.objects[at - 1] = (text, b"/Me Do\n" + data)
    bad("broken-form-loop", "drawing that contains itself", make(itself), "either")

    def bomb(pdf, at):
        pack = zlib.compressobj(9)
        data = b"".join([pack.compress(b" " * 1000000) for _ in range(90)] + [pack.compress(page.data.encode()), pack.flush()])
        pdf.objects[at - 1] = ("/Filter[/FlateDecode/FlateDecode]", zlib.compress(data, 9))
    bad("broken-bomb", "under a kilobyte that unpacks to 90 MB before the drawing starts", make(bomb), "either", slow=True)

    pdf = Pdf("1.4")
    pages, own, at = [Page(w, h) for _ in range(5)], [], []
    for p in pages:
        start = pdf.next
        at.append(p.put(pdf, False))
        own.append([at[-1], start])
    pdf.finish(at)
    data = linearized(pdf, at, own)
    keep("broken", "broken-cut-linearized", "web download of five pages cut after the second: the first page alone is whole", data[:len(data) * 6 // 10], 5, [], expect="error")


GROUPS = [sizes, orientation, boxes, text, vectors, images, structure, broken]


def main():
    for group in GROUPS:
        group()
    out = HERE / "pdf"
    out.mkdir(exist_ok=True)
    rows = ",\n".join(json.dumps(row, ensure_ascii=False, separators=(",", ":")) for row in INDEX)
    files = {out / f"{name}.pdf": data for name, data in FILES.items()} | {HERE / "index.json": f"[\n{rows}\n]\n".encode()}
    old = {p for p in out.glob("*.pdf")} - set(files)
    changed = [p for p, data in files.items() if not p.exists() or p.read_bytes() != data] + sorted(old)
    if "--check" in sys.argv:
        print("\n".join(str(p) for p in changed) or "up to date")
        return bool(changed)
    for p, data in files.items():
        p.write_bytes(data)
    for p in old:
        p.unlink()
    print(f"{len(FILES)} files, {sum(map(len, FILES.values())) // 1024} KB, {len(changed)} changed")


if __name__ == "__main__":
    sys.exit(main())
