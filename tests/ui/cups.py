"""A pretend CUPS on a private socket, so the screen tests print for real and touch no queue.

It has no printers to list, accepts jobs for any name, and finishes a job a third of a second after it is
released. Asking about the queue "piduf-teste-estraga" damages the sheets in the cache folder. The queue
"piduf-teste-troca" takes page images for something else, as a CUPS that does not know them."""
import os, shutil, socket, struct, threading, time
from pathlib import Path

INTEGER, ENUM, BOOLEAN, NAME, KEYWORD, URI, CHARSET, LANGUAGE = 0x21, 0x23, 0x22, 0x42, 0x44, 0x45, 0x47, 0x48
OPERATION, JOB, PRINTER = 1, 2, 4
PENDING, HELD, PROCESSING, CANCELED, COMPLETED = 3, 4, 5, 7, 9


def attribute(tag, name, value):
    if tag in (INTEGER, ENUM):
        value = struct.pack(">i", value)
    elif tag == BOOLEAN:
        value = bytes([value])
    else:
        value = value.encode()
    return struct.pack(">BH", tag, len(name)) + name.encode() + struct.pack(">H", len(value)) + value


class Cups:
    def __init__(self, path, cache, damaged, released=None):
        self.cache, self.damaged, self.released = Path(cache), damaged, released
        self.jobs, self.done = {}, []
        self.lock = threading.Lock()
        self.server = socket.socket(socket.AF_UNIX)
        self.server.bind(path)
        # The same on a port, for ipptool, which the launcher uses.
        tcp = socket.create_server(("127.0.0.1", 0))
        self.port = tcp.getsockname()[1]
        for server in (self.server, tcp):
            server.listen(16)
            threading.Thread(target=self.accept, args=(server,), daemon=True).start()

    def accept(self, server):
        while True:
            client, _ = server.accept()
            threading.Thread(target=self.talk, args=(client,), daemon=True).start()

    def talk(self, client):
        with client, client.makefile("rb") as f:
            while first := f.readline():
                heads = {}
                while (line := f.readline().strip()):
                    k, _, v = line.decode().partition(":")
                    heads[k.lower()] = v.strip()
                if "100-continue" in heads.get("expect", ""):
                    client.sendall(b"HTTP/1.1 100 Continue\r\n\r\n")
                body = b""
                if heads.get("transfer-encoding") == "chunked":
                    while size := int(f.readline() or b"0", 16):
                        body += f.read(size)
                        f.readline()
                    f.readline()
                else:
                    body = f.read(int(heads.get("content-length", 0)))
                if not first.startswith(b"POST"):
                    client.sendall(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                    continue
                with self.lock:
                    answer = self.answer(body)
                client.sendall(b"HTTP/1.1 200 OK\r\nContent-Type: application/ipp\r\nContent-Length: %d\r\n\r\n" % len(answer) + answer)

    def answer(self, body):
        op, number = struct.unpack(">HI", body[2:8])
        asked, given, document = self.read(body[8:])
        status, groups = 0, []
        queue = asked.get("printer-uri", b"").decode().rsplit("/", 1)[-1]
        wanted = int(asked["job-uri"].decode().rsplit("/", 1)[-1]) if "job-uri" in asked else struct.unpack(">i", asked["job-id"])[0] if "job-id" in asked else 0
        job = self.jobs.get(wanted)
        self.done.append(op)
        if op == 0x0B:
            if queue == "piduf-teste-estraga":
                for sheet in self.cache.glob("piduf/sheet*.pdf"):
                    shutil.copy(self.damaged, sheet)
            groups.append((PRINTER, self.printer(queue)))
        elif op in (0x05, 0x02):
            wanted = len(self.jobs) + 1
            job = self.jobs[wanted] = {"state": HELD if b"indefinite" in given else PROCESSING, "queue": queue, "given": given, "name": asked.get("job-name", b"").decode(), "released": time.monotonic(), "document": b""}
            groups.append((JOB, self.describe(wanted, job)))
        elif op == 0x0A:
            finished = asked.get("which-jobs") == b"completed"
            groups += [(JOB, self.describe(i, j)) for i, j in self.jobs.items() if (self.state(j) >= CANCELED) == finished]
        elif wanted and not job:
            status = 0x0406
        elif op == 0x09:
            groups.append((JOB, self.describe(wanted, job)))
        elif op == 0x06:
            job["document"] += document
            groups.append((JOB, self.describe(wanted, job)))
        elif op == 0x08:
            job["state"] = CANCELED
        elif op == 0x0C:
            job["state"] = HELD
        elif op == 0x0D:
            if self.released:
                self.released(job)
            job["state"], job["released"] = PROCESSING, time.monotonic()
        elif op != 0x4002 and op != 0x04:
            status = 0x0406
        out = struct.pack(">BBHI", 2, 0, status, number) + bytes([OPERATION]) + attribute(CHARSET, "attributes-charset", "utf-8") + attribute(LANGUAGE, "attributes-natural-language", "pt-br")
        return out + b"".join(bytes([tag]) + attrs for tag, attrs in groups) + b"\x03"

    def read(self, data):
        """Operation attributes by name, the job attributes as they came, and the document."""
        asked, given, group, at = {}, b"", 0, 0
        while at < len(data) and data[at] != 3:
            if data[at] < 16:
                group, at = data[at], at + 1
                continue
            start = at
            n = struct.unpack(">H", data[at + 1:at + 3])[0]
            name = data[at + 3:at + 3 + n].decode()
            at += 3 + n
            size = struct.unpack(">H", data[at:at + 2])[0]
            value = data[at + 2:at + 2 + size]
            at += 2 + size
            if group == OPERATION and name:
                asked[name] = value
            elif group == JOB:
                given += data[start:at]
        return asked, given, data[at + 1:]

    def printer(self, name):
        return (attribute(NAME, "printer-name", name) + attribute(URI, "printer-uri-supported", f"ipp://localhost/printers/{name}") + attribute(ENUM, "printer-state", 3)
                + attribute(KEYWORD, "printer-state-reasons", "none") + attribute(BOOLEAN, "printer-is-accepting-jobs", 1) + attribute(URI, "device-uri", "file:///dev/null"))

    def state(self, job):
        if job["queue"] == "piduf-teste-ocupada" and job["state"] == PROCESSING and time.monotonic() - job["released"] < 1:
            return PENDING  # behind another job
        if job["state"] == PROCESSING and time.monotonic() - job["released"] > 0.33:
            job["state"] = COMPLETED
        return job["state"]

    def kind(self, job):
        """What CUPS finds out by the first bytes."""
        known = {b"UNIRAST\0": "image/urf", b"RaS2": "image/pwg-raster", b"%PDF": "application/pdf"}
        found = next((v for k, v in known.items() if job["document"].startswith(k)), "application/octet-stream")
        return "application/octet-stream" if job["queue"] == "piduf-teste-troca" and found != "application/pdf" else found

    def describe(self, number, job):
        return (attribute(INTEGER, "job-id", number) + attribute(URI, "job-uri", f"ipp://localhost/jobs/{number}") + attribute(ENUM, "job-state", self.state(job)) + attribute(KEYWORD, "job-state-reasons", "none")
                + attribute(URI, "job-printer-uri", f"ipp://localhost/printers/{job['queue']}") + attribute(NAME, "job-name", job["name"]) + attribute(NAME, "job-originating-user-name", os.environ["USER"])
                + attribute(0x49, "document-format-detected", self.kind(job)) + attribute(INTEGER, "job-k-octets", (len(job["document"]) + 1023) // 1024) + job["given"])


def received(cups):
    """What each queue got in pixels.qml, and what became of it: format, pages, state."""
    out = []
    for job in cups.jobs.values():
        data, pages = job["document"], 0
        if data.startswith(b"UNIRAST\0"):
            kind, head = "urf", data[12:44]
        elif data.startswith(b"RaS2"):
            kind, head = "pwg", data[4:1800]
        else:
            kind, head = data[:4].decode(errors="replace"), b""
        # Every page starts with the same header.
        pages = data.count(head) if head else 0
        copies = next((v for v in (1, 2) if b"copies\0\x04" + v.to_bytes(4, "big") in job["given"]), None)
        out.append((job["queue"].rsplit("-", 1)[-1], kind, pages, copies, cups.state(job)))
    return out


WANTED = {"pixels": [("urf", "urf", 6, 1, 9), ("pwg", "pwg", 6, 1, 9), ("pdf", "%PDF", 0, 2, 9), ("troca", "urf", 6, 1, 7), ("troca", "%PDF", 0, 2, 9)],
          # The test page goes as any job does: page images where the queue takes them, a PDF where not.
          "trial": [("urf", "urf", 1, 1, 9), ("urf", "urf", 1, 1, 9), ("pdf", "%PDF", 0, 1, 9)]}
