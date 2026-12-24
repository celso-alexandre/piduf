"""page.py <file> <pages>: a PDF whose pages are a thick black frame, so a picture of the window shows if it was drawn."""
import pathlib, sys


def make(path, pages=2):
    text = b"0 g 30 30 535 782 re f 1 g 60 60 475 722 re f"
    kids = " ".join(f"{4 + i} 0 R" for i in range(pages))
    objects = [b"<</Type/Catalog/Pages 2 0 R>>", f"<</Type/Pages/Kids[{kids}]/Count {pages}>>".encode(), b"<</Length %d>>stream\n%s\nendstream" % (len(text), text)]
    objects += [b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 3 0 R>>"] * pages
    pdf, at = bytearray(b"%PDF-1.4\n"), []
    for i, body in enumerate(objects):
        at.append(len(pdf))
        pdf += b"%d 0 obj%s\nendobj\n" % (i + 1, body)
    start = len(pdf)
    pdf += b"xref\n0 %d\n0000000000 65535 f \n" % (len(at) + 1) + b"".join(b"%010d 00000 n \n" % a for a in at)
    pdf += b"trailer<</Size %d/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF" % (len(at) + 1, start)
    pathlib.Path(path).write_bytes(pdf)


if __name__ == "__main__":
    make(sys.argv[1], int(sys.argv[2]))
