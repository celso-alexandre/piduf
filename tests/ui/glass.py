#!/usr/bin/python3 -I
"""A pretend printer and scanner: turns the first page of a job into the image of its sheet on a glass.

Copied as "scanimage" next to a scanimage.json, it stands in for SANE's program: it writes down its
arguments and does what "mode" says, scanning the job kept in "paper"."""
import json, pathlib, subprocess, sys, time, zlib

MM = 25.4
GLASS = (216.0, 300.0)
WHITE, INK, LID, SHADE = 232, 45, 246, 212
ABOUT = """
All options specific to device `x':
  Scan mode:
    --mode Lineart|Gray|Color [Lineart]
    --resolution 75|150|300|600dpi [75]
    --source Flatbed|ADF [ADF]
  Geometry:
    -l 0..215.9mm [0]
    -t 0..299.4mm [0]
    -x 0..215.9mm [215.9]
    -y 0..299.4mm [299.4]
"""


def drawn(job):
    """Rows of grey and dots per inch, from page images or a PDF."""
    if job.startswith(b"%PDF"):
        out = subprocess.run(["/usr/bin/pdftoppm", "-gray", "-r", "300", "-f", "1", "-l", "1", "-"], input=job, capture_output=True, check=True).stdout
        head = out.split(b"\n", 3)
        w, h = map(int, head[1].split())
        return [head[3][y * w:(y + 1) * w] for y in range(h)], 300
    if not job.startswith(b"UNIRAST\0"):
        raise ValueError("neither URF nor PDF")
    bpp, number = job[12] // 8, lambda at: int.from_bytes(job[at:at + 4], "big")
    w, h, dpi, at, rows = number(24), number(28), number(32), 44, []
    while len(rows) < h:
        times, row, at = job[at] + 1, bytearray(), at + 1
        while len(row) < w * bpp:
            code, at = job[at], at + 1
            if code == 128:
                row += b"\xff" * (w * bpp - len(row))
            elif code < 128:
                row += job[at:at + bpp] * (code + 1)
                at += bpp
            else:
                row += job[at:at + (257 - code) * bpp]
                at += (257 - code) * bpp
        rows += [bytes(row[::bpp])] * times
    return rows, dpi


def scanned(job, dpi=300, scale=1.0, corner=(3.0, 1.5), lying=False):
    """The sheet on the glass, printed at `scale` around its middle."""
    rows, own = drawn(job)
    levels = bytes(INK + v * (WHITE - INK) // 255 for v in range(256))
    w, h = round(len(rows[0]) * dpi / own), round(len(rows) * dpi / own)

    def source(n, total):
        """For each dot of the paper, the dot of the page printed there."""
        return [int((i + 0.5 - n / 2) / scale * total / n + total / 2) for i in range(n)]
    across = source(w, len(rows[0]))
    inside = [i for i, x in enumerate(across) if 0 <= x < len(rows[0])]
    left, right = inside[0], w - inside[-1] - 1
    pick = [across[i] for i in inside]
    sheet = []
    for y in source(h, len(rows)):
        row = rows[y] if 0 <= y < len(rows) else b"\xff" * len(rows[0])
        sheet.append((b"\xff" * left + bytes(map(row.__getitem__, pick)) + b"\xff" * right).translate(levels))
    if lying:
        sheet = [bytes(row[i] for row in reversed(sheet)) for i in range(w)]
        w, h = h, w
    gw, gh = (round(v * dpi / MM) for v in GLASS)
    x0, y0 = (round(v * dpi / MM) for v in corner)
    edge = 4
    out = []
    for y in range(gh):
        if y0 <= y < y0 + h:
            row = bytes([LID]) * (x0 - edge) + bytes([SHADE]) * edge + sheet[y - y0] + bytes([SHADE]) * edge
        elif y0 - edge <= y < y0 + h + edge:
            row = bytes([LID]) * (x0 - edge) + bytes([SHADE]) * (w + 2 * edge)
        else:
            row = b""
        out.append(row[:gw].ljust(gw, bytes([LID])))
    return out


def pgm(rows):
    return b"P5\n# SANE data follows\n%d %d\n255\n" % (len(rows[0]), len(rows)) + b"".join(rows)


def png(rows, dpi):
    chunk = lambda kind, body: len(body).to_bytes(4, "big") + kind + body + zlib.crc32(kind + body).to_bytes(4, "big")
    size = len(rows[0]).to_bytes(4, "big") + len(rows).to_bytes(4, "big")
    dots = round(dpi / 0.0254).to_bytes(4, "big") * 2 + b"\1"
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", size + b"\x08\0\0\0\0") + chunk(b"pHYs", dots) + chunk(b"IDAT", zlib.compress(b"".join(b"\0" + r for r in rows), 1)) + chunk(b"IEND", b"")


def scanimage(arguments):
    here = pathlib.Path(sys.argv[0]).resolve().parent
    given = json.loads((here / "scanimage.json").read_text())
    with (here / "scanimage.log").open("a") as log:
        log.write(json.dumps(arguments) + "\n")
    mode, out = given.get("mode", "good"), sys.stdout.buffer
    if "-f" in arguments:
        found = ["[12:00:00] words of a driver", "", "v4l:/dev/video0\tvirtual device\tNoname Room camera", "cam:1\tstill camera\tNoname Camera"]
        if mode != "none":
            found.append("net:printer;1\tflatbed scanner\tTeste Multi_funcional")
        out.write("".join(f + "\n" for f in found).encode())
    elif mode == "blocked":
        sys.exit("scanimage: open of device net:printer;1 failed: Error during device I/O")
    elif "-A" in arguments:
        out.write(b"[12:00:00] words of a driver\n" + ABOUT.encode())
    elif mode == "endless":
        # With an end after all, so that a broken limit cannot fill the memory.
        for _ in range(20):
            out.write(bytes(1 << 20))
    elif mode == "slow":
        time.sleep(60)
    else:
        if mode == "rounded":
            print("scanimage: rounded value of resolution from 300 to 299", file=sys.stderr)
        out.write(pgm(scanned(pathlib.Path(given["paper"]).read_bytes())) if given.get("paper") else b"P5 2 2 255\nabcd")


if __name__ == "__main__":
    scanimage(sys.argv[1:])
