"""Writes PDF files by hand, so every odd structure is on purpose and every byte is repeatable."""
import hashlib
import re
import struct
import zlib


def num(v):
    return f"{v:.4f}".rstrip("0").rstrip(".") if isinstance(v, float) else str(v)


def nums(*v):
    return " ".join(num(x) for x in v)


class Pdf:
    """Object 1 is the catalog and object 2 the page tree."""

    def __init__(self, version="1.7"):
        self.version = version
        self.objects = {}
        self.next = 3
        self.catalog = ""
        self.tree = ""

    def reserve(self):
        self.next += 1
        return self.next - 1

    def add(self, text, at=None):
        at = at or self.reserve()
        self.objects[at] = (text, None)
        return at

    def stream(self, data, extra="", pack=True, at=None):
        data = data.encode("latin-1") if isinstance(data, str) else data
        if pack:
            data = zlib.compress(data, 9)
            extra += "/Filter/FlateDecode"
        at = at or self.reserve()
        self.objects[at] = (extra, data)
        return at

    def finish(self, pages):
        self.objects[1] = (f"<</Type/Catalog/Pages 2 0 R{self.catalog}>>", None)
        if 2 not in self.objects:
            kids = " ".join(f"{p} 0 R" for p in pages)
            self.objects[2] = (f"<</Type/Pages/Count {len(pages)}/Kids[{kids}]{self.tree}>>", None)

    @staticmethod
    def body(text, data):
        if data is None:
            return text.encode("latin-1")
        return f"<<{text}/Length {len(data)}>>\nstream\n".encode("latin-1") + data + b"\nendstream"

    def head(self):
        return f"%PDF-{self.version}\n%\u00e2\u00e3\u00cf\u00d3\n".encode("latin-1")

    def save(self, crypt=None):
        out, at = bytearray(self.head()), {}
        for n, (text, data) in sorted(self.objects.items()):
            at[n] = len(out)
            if crypt and data is not None:
                data = crypt.lock(n, data)
            out += f"{n} 0 obj\n".encode() + self.body(text, data) + b"\nendobj\n"
        extra = ""
        if crypt:
            at[self.next] = len(out)
            out += f"{self.next} 0 obj\n{crypt.dictionary}\nendobj\n".encode("latin-1")
            extra = f"/Encrypt {self.next} 0 R/ID[<{crypt.id.hex()}><{crypt.id.hex()}>]"
        return bytes(out + table(at, len(out), extra))

    def save_packed(self):
        """Objects inside object streams, and a cross reference stream in place of the table."""
        out, rows, plain = bytearray(self.head()), {0: (0, 0, 65535)}, []
        for n, (text, data) in sorted(self.objects.items()):
            if data is None:
                plain.append((n, text.encode("latin-1")))
                continue
            rows[n] = (1, len(out), 0)
            out += f"{n} 0 obj\n".encode() + self.body(text, data) + b"\nendobj\n"
        number = self.next
        for start in range(0, len(plain), 50):
            part, index, joined = plain[start:start + 50], "", b""
            for i, (n, text) in enumerate(part):
                index += f"{n} {len(joined)} "
                joined += text + b"\n"
                rows[n] = (2, number, i)
            rows[number] = (1, len(out), 0)
            packed = zlib.compress(index.encode() + joined, 9)
            out += f"{number} 0 obj\n".encode() + self.body(f"/Type/ObjStm/N {len(part)}/First {len(index)}/Filter/FlateDecode", packed) + b"\nendobj\n"
            number += 1
        start = len(out)
        rows[number] = (1, start, 0)
        raw = b"".join(struct.pack(">BIH", *rows.get(n, (0, 0, 0))) for n in range(number + 1))
        # PNG "up" predictor, as most programs write it.
        lines, last = b"", bytes(7)
        for i in range(0, len(raw), 7):
            row = raw[i:i + 7]
            lines += b"\x02" + bytes((a - b) & 255 for a, b in zip(row, last))
            last = row
        out += f"{number} 0 obj\n".encode() + self.body(f"/Type/XRef/Size {number + 1}/Root 1 0 R/W[1 4 2]/Filter/FlateDecode/DecodeParms<</Predictor 12/Columns 7>>", zlib.compress(lines, 9))
        return bytes(out + f"\nendobj\nstartxref\n{start}\n%%EOF\n".encode())


def table(at, start, extra="", size=None):
    """A cross reference table for the objects in `at`, one section for each run of numbers."""
    size = size or max(at) + 1
    at = dict(at)
    if "/Prev" not in extra:
        at[0] = None
    text, numbers = "xref\n", sorted(at)
    i = 0
    while i < len(numbers):
        j = i
        while j + 1 < len(numbers) and numbers[j + 1] == numbers[j] + 1:
            j += 1
        text += f"{numbers[i]} {j - i + 1}\n"
        text += "".join("0000000000 65535 f \n" if at[n] is None else f"{at[n]:010} 00000 n \n" for n in numbers[i:j + 1])
        i = j + 1
    return f"{text}trailer\n<</Size {size}/Root 1 0 R{extra}>>\nstartxref\n{start}\n%%EOF\n".encode()


def update(old, changes, size):
    """Appends a new version of some objects, as an editor does when it saves on top."""
    out, at = bytearray(old), {}
    for n, (text, data) in sorted(changes.items()):
        at[n] = len(out)
        out += f"{n} 0 obj\n".encode() + Pdf.body(text, data) + b"\nendobj\n"
    before = int(old.rsplit(b"startxref", 1)[1].split()[0])
    return bytes(out + table(at, len(out), f"/Prev {before}", size))


def bits(values):
    """(value, width) pairs packed into bytes, high bit first."""
    text = "".join(f"{v:0{w}b}" for v, w in values if w)
    text += "0" * (-len(text) % 8)
    return bytes(int(text[i:i + 8], 2) for i in range(0, len(text), 8))


def linearized(pdf, pages, own):
    """Web view order: the first page and a hint table come before the rest. `own` lists the objects of each page."""
    first = [1, *own[0]]
    rest = [n for n in sorted(pdf.objects) if n not in first]
    # The table at the end has to start at object 0, so the first page takes the highest numbers.
    new = {n: i + 1 for i, n in enumerate([*rest, *first])}
    renamed = lambda text: re.sub(r"(\d+) 0 R\b", lambda m: f"{new[int(m[1])]} 0 R", text)
    lin, hint = len(new) + 1, len(new) + 2
    chunk = lambda n: f"{new[n]} 0 obj\n".encode() + pdf.body(renamed(pdf.objects[n][0]), pdf.objects[n][1]) + b"\nendobj\n"

    def lay(shape):
        at, out = {}, bytearray(pdf.head())
        at[lin] = len(out)
        length, hint_from, hint_size, end, main = shape
        out += f"{lin} 0 obj\n<</Linearized 1/L {length:010}/H[{hint_from:010} {hint_size:010}]/O {new[pages[0]]}/E {end:010}/N {len(pages)}/T {main:010}>>\nendobj\n".encode()
        front = len(out)
        room = 20 * len(at) + 20 * len(first) + 200
        out += b" " * room
        at[new[1]] = len(out)
        out += chunk(1)
        at[hint] = hint_from = len(out)
        spans = [sum(len(chunk(n)) for n in o) for o in own]
        parts = [len(chunk(n)) for n in own[0]]
        wide = lambda v: max(v).bit_length()
        few, least = min(map(len, own)), min(spans)
        counts, lengths = [len(o) - few for o in own], [s - least for s in spans]
        table1 = struct.pack(">IIHIHIHIHHHHH", few, hint_from, wide(counts), least, wide(lengths), 0, 0, least, wide(lengths), 0, 0, 0, 1)
        for column in (counts, lengths, lengths):
            table1 += bits([(v, wide(column)) for v in column])
        extra = [p - min(parts) for p in parts]
        table2 = struct.pack(">IIIIHIH", 0, 0, len(parts), len(parts), 0, min(parts), wide(extra))
        table2 += bits([(v, wide(extra)) for v in extra]) + bits([(0, 1) for _ in parts])
        out += f"{hint} 0 obj\n".encode() + pdf.body(f"/S {len(table1)}", table1 + table2) + b"\nendobj\n"
        hint_size = len(out) - hint_from
        for n in own[0]:
            at[new[n]] = len(out)
            out += chunk(n)
        end = len(out)
        for n in rest:
            at[new[n]] = len(out)
            out += chunk(n)
        main = len(out)
        out += table({new[n]: at[new[n]] for n in rest}, front).replace(b"/Root 1 0 R", b"")
        near = table({n: v for n, v in at.items() if n > len(rest)}, 0, f"/Prev {main}", hint + 1).replace(b"/Root 1 0 R", f"/Root {new[1]} 0 R".encode())
        assert len(near) <= room
        out[front:front + room] = near.ljust(room)
        return bytes(out), (len(out), hint_from, hint_size, end, main + len(f"xref\n0 {len(rest) + 1}"))

    return lay(lay((0,) * 5)[1])[0]


PAD = bytes.fromhex("28BF4E5E4E758A4164004E56FFFA01082E2E00B6D0683E802F0CA9FE6453697A")


def rc4(key, data):
    s, j, out = list(range(256)), 0, bytearray()
    for i in range(256):
        j = (j + s[i] + key[i % len(key)]) & 255
        s[i], s[j] = s[j], s[i]
    i = j = 0
    for c in data:
        i = (i + 1) & 255
        j = (j + s[i]) & 255
        s[i], s[j] = s[j], s[i]
        out.append(c ^ s[(s[i] + s[j]) & 255])
    return bytes(out)


class Rc4:
    """128 bit RC4. Only streams are locked, so documents that use it hold no strings elsewhere."""

    def __init__(self, user, owner, allow=-3904):
        md5 = lambda b: hashlib.md5(b).digest()
        pad = lambda p: (p.encode() + PAD)[:32]
        self.id = md5(b"piduf test " + user.encode())
        key = md5(pad(owner))
        for _ in range(50):
            key = md5(key)
        o = pad(user)
        for i in range(20):
            o = rc4(bytes(b ^ i for b in key), o)
        self.key = md5(pad(user) + o + struct.pack("<i", allow) + self.id)
        for _ in range(50):
            self.key = md5(self.key)
        u = md5(PAD + self.id)
        for i in range(20):
            u = rc4(bytes(b ^ i for b in self.key), u)
        self.dictionary = f"<</Filter/Standard/V 2/R 3/Length 128/P {allow}/O<{o.hex()}>/U<{(u + bytes(16)).hex()}>>>"

    def lock(self, n, data):
        return rc4(hashlib.md5(self.key + struct.pack("<I", n)[:3] + b"\0\0").digest(), data)


class Aes256:
    """The PDF 2.0 scheme, with fixed salts so that the file never changes."""

    def __init__(self, user, owner, allow=-4):
        self.id = hashlib.md5(b"piduf test aes").digest()
        self.key = hashlib.sha256(b"piduf file key").digest()
        salt = lambda n: hashlib.sha256(n).digest()[:8]
        u, o = user.encode(), owner.encode()
        U = self.hash(u, salt(b"1")) + salt(b"1") + salt(b"2")
        UE = self.cbc(self.hash(u, salt(b"2")), bytes(16), self.key)
        O = self.hash(o, salt(b"3"), U) + salt(b"3") + salt(b"4")
        OE = self.cbc(self.hash(o, salt(b"4"), U), bytes(16), self.key)
        perms = self.ecb(struct.pack("<i", allow) + b"\xff" * 4 + b"Tadb" + b"test")
        self.dictionary = (f"<</Filter/Standard/V 5/R 6/Length 256/P {allow}/U<{U.hex()}>/UE<{UE.hex()}>/O<{O.hex()}>/OE<{OE.hex()}>"
                           f"/Perms<{perms.hex()}>/CF<</StdCF<</AuthEvent/DocOpen/CFM/AESV3/Length 32>>>>/StmF/StdCF/StrF/StdCF>>")

    @staticmethod
    def cbc(key, iv, data):
        from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
        e = Cipher(algorithms.AES(key), modes.CBC(iv)).encryptor()
        return e.update(data) + e.finalize()

    def ecb(self, data):
        return self.cbc(self.key, bytes(16), data)

    def hash(self, password, salt, more=b""):
        k = hashlib.sha256(password + salt + more).digest()
        i = 0
        while True:
            e = self.cbc(k[:16], k[16:32], (password + k + more) * 64)
            k = (hashlib.sha256, hashlib.sha384, hashlib.sha512)[sum(e[:16]) % 3](e).digest()
            i += 1
            if i >= 64 and e[-1] <= i - 32:
                return k[:32]

    def lock(self, n, data):
        iv = hashlib.md5(b"iv%d" % n).digest()
        pad = 16 - len(data) % 16
        return iv + self.cbc(self.key, iv, data + bytes([pad]) * pad)
