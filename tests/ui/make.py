"""Writes the PDFs for the screen tests: make.py <folder>.

pattern.pdf  4 pages, a black frame with a white middle and two QR-like pictures at the top: one in
             colour with big squares on the right, and on the left a dense one bit picture,
             1060 pixels in 43 points, as invoices have.
many.pdf     the same, 24 pages.
doubt.pdf    the same page three times: whole, with a stamp that is not in the file, and without a size.
damaged.pdf  the sheets of pages 1 to 3 of pattern.pdf, without the big picture on the third.
turn.pdf     a standing and a lying A4 page with a red mark left of and above the middle.
pages.pdf    4 pages, each all red but for its number of steps of green: 40, 80, 120, 160.
sample.pdf   3 lying pages with art up to the edges and words, for the pictures."""
import sys

A4 = (595.28, 841.89)
SIDE = 41
QR = b"q 123 0 0 123 400 649 cm /Q Do Q "


def dark(x, y):
    """Same rule as in qr.qml."""
    return (3 * x * x + 5 * y + x * y) % 7 < 3


def dense():
    rows = []
    for y in range(53):
        line = 0
        for x in range(53):
            line = line << 20 | (0 if dark(x, y) else 0xFFFFF)
        rows.append((line << 4).to_bytes(133, "big") * 20)
    return b"".join(rows)


def stream(head, body):
    return b"<<%s/Length %d>>stream\n%s\nendstream" % (head, len(body), body)


def write(path, pages):
    """Each page is its size, if it has one, and its content."""
    picture = bytes(0 if dark(x, y) else 255 for y in range(SIDE) for x in range(SIDE) for _ in range(3))
    kids = " ".join(f"{6 + 2 * i} 0 R" for i in range(len(pages)))
    objects = [
        b"<</Type/Catalog/Pages 2 0 R>>",
        f"<</Type/Pages/Kids[{kids}]/Count {len(pages)}>>".encode(),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica-Bold>>",
        stream(b"/Type/XObject/Subtype/Image/Width %d/Height %d/ColorSpace/DeviceRGB/BitsPerComponent 8" % (SIDE, SIDE), picture),
        stream(b"/Type/XObject/Subtype/Image/Width 1060/Height 1060/ColorSpace/DeviceGray/BitsPerComponent 1", dense()),
    ]
    for i, (size, content) in enumerate(pages):
        box = f"/MediaBox[0 0 {size[0]} {size[1]}]" if size else ""
        objects.append(f"<</Type/Page/Parent 2 0 R{box}/Contents {7 + 2 * i} 0 R/Resources<</Font<</F 3 0 R>>/XObject<</Q 4 0 R/D 5 0 R>>>>>>".encode())
        objects.append(stream(b"", content))
    pdf, at = bytearray(b"%PDF-1.4\n"), []
    for i, body in enumerate(objects):
        at.append(len(pdf))
        pdf += b"%d 0 obj%s\nendobj\n" % (i + 1, body)
    start = len(pdf)
    pdf += b"xref\n0 %d\n0000000000 65535 f \n" % (len(at) + 1)
    pdf += b"".join(b"%010d 00000 n \n" % a for a in at)
    pdf += b"trailer<</Size %d/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF" % (len(at) + 1, start)
    with open(path, "wb") as f:
        f.write(pdf)


def main(folder):
    page = b"0 g 30 30 535 782 re f 1 g 60 60 475 722 re f " + QR + b"q 43 0 0 43 80 729 cm /D Do Q"
    write(f"{folder}/pattern.pdf", [((595, 842), page)] * 4)
    write(f"{folder}/doubt.pdf", [((595, 842), page), ((595, 842), page + b" /Carimbo Do"), (None, page)])
    write(f"{folder}/many.pdf", [((595, 842), page)] * 24)
    centred = b"1 0 0 1 0.14 -0.055 cm "
    write(f"{folder}/damaged.pdf", [(A4, centred + page)] * 2 + [(A4, centred + page.replace(QR, b""))])
    # Off the middle by 80 to the left and 60 up, so every turn at 100% still shows it.
    mark = lambda w, h: b"0.8 0 0 rg %f %f 40 40 re f 0 0 0.8 rg %f %f 16 16 re f" % (w / 2 - 100, h / 2 + 40, w / 2 + 50, h / 2 - 90)
    write(f"{folder}/turn.pdf", [(A4, mark(*A4)), (A4[::-1], mark(*A4[::-1]))])
    write(f"{folder}/pages.pdf", [(A4, b"1 %f 0 rg 0 0 596 842 re f" % (40 * (i + 1) / 255)) for i in range(4)])
    words = ["convite", "caneca", "porta-retrato"]
    write(f"{folder}/sample.pdf", [(A4[::-1], f"{0.97 - i * 0.2} 0.73 {0.65 + i * 0.15} rg 0 0 842 596 re f 0.9 0.56 0.49 rg 0 0 842 170 re f 0.23 0.23 0.31 rg 130 170 170 230 re f 0.96 0.94 0.9 rg 330 170 180 270 re f 0.85 0.51 0.17 rg 540 170 170 230 re f 1 g BT /F 54 Tf 250 80 Td ({word}) Tj ET".encode()) for i, word in enumerate(words)])


main(sys.argv[1])
