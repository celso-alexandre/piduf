"""A pretend CUPS with one queue: records jobs and prints nothing."""
import http.server, os, socketserver, struct, threading

PPD = """*PPD-Adobe: "4.3"
*FormatVersion: "4.3"
*FileVersion: "1.0"
*LanguageVersion: English
*LanguageEncoding: ISOLatin1
*PCFileName: "TESTE.PPD"
*Manufacturer: "Teste"
*Product: "(Teste)"
*ModelName: "Teste"
*ShortNickName: "Teste"
*NickName: "Teste"
*PSVersion: "(3010.000) 0"
*LanguageLevel: "3"
*ColorDevice: True
*DefaultColorSpace: RGB
*cupsVersion: 2.4
*cupsFilter2: "application/vnd.cups-pdf application/pdf 0 -"
*OpenUI *PageSize/Media Size: PickOne
*DefaultPageSize: A4
*PageSize A4/A4: "<</PageSize[595 842]>>setpagedevice"
*CloseUI: *PageSize
*OpenUI *PageRegion/Media Size: PickOne
*DefaultPageRegion: A4
*PageRegion A4/A4: "<</PageSize[595 842]>>setpagedevice"
*CloseUI: *PageRegion
*DefaultImageableArea: A4
*ImageableArea A4/A4: "8.5 8.5 586.5 833.5"
*DefaultPaperDimension: A4
*PaperDimension A4/A4: "595 842"
*OpenUI *ColorModel/Output Mode: PickOne
*DefaultColorModel: RGB
*ColorModel Gray/Grayscale: ""
*ColorModel RGB/Color: ""
*CloseUI: *ColorModel
*DefaultFont: Courier
"""


def attribute(tag, name, *values):
    out = b""
    for i, v in enumerate(values):
        raw = struct.pack(">i", v) if tag in (0x21, 0x23) else bytes([v]) if tag == 0x22 else v.encode()
        key = name.encode() if i == 0 else b""
        out += bytes([tag]) + struct.pack(">H", len(key)) + key + struct.pack(">H", len(raw)) + raw
    return out


def parse(body):
    """Attributes as (group, tag, name, raw value)."""
    out, i, group, name = [], 8, 0, b""
    while body[i] != 3:
        tag = body[i]; i += 1
        if tag < 0x10:
            group = tag
            continue
        size = struct.unpack_from(">H", body, i)[0]; key = body[i + 2:i + 2 + size]; i += 2 + size
        size = struct.unpack_from(">H", body, i)[0]; value = body[i + 2:i + 2 + size]; i += 2 + size
        name = key or name
        out.append((group, tag, name.decode(), value))
    return out, body[i + 1:]


class Cups:
    def __init__(self, path):
        self.jobs, self.ops, self.document, self.reasons = {}, [], b"", "none"
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def address_string(self):
                return "test"

            def log_message(self, *_):
                pass

            def do_GET(self):
                self.reply(PPD.encode(), "application/vnd.cups-ppd")

            def do_POST(self):
                if "chunked" in self.headers.get("Transfer-Encoding", ""):
                    body = b""
                    while size := int(self.rfile.readline(), 16):
                        body += self.rfile.read(size)
                        self.rfile.readline()
                    self.rfile.readline()
                else:
                    body = self.rfile.read(int(self.headers["Content-Length"]))
                self.reply(outer.answer(body), "application/ipp")

            def reply(self, data, kind):
                self.send_response(200)
                self.send_header("Content-Type", kind)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        class Local(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
            daemon_threads = True

        self.local = Local(str(path), Handler)
        self.tcp = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.tcp.server_address[1]
        for server in (self.local, self.tcp):
            threading.Thread(target=server.serve_forever, daemon=True).start()

    def answer(self, body):
        op, number = struct.unpack_from(">HI", body, 2)
        given, document = parse(body)
        self.ops.append(op)
        get = {n: v for _, _, n, v in given}
        printer = attribute(0x42, "printer-name", "teste") + attribute(0x41, "printer-info", "Impressora de teste") + attribute(0x41, "printer-make-and-model", "Teste")
        printer += attribute(0x45, "device-uri", f"ipp://localhost:{self.port}/ipp/print") + attribute(0x23, "printer-state", 3)
        printer += attribute(0x44, "printer-state-reasons", *self.reasons.split(",")) + attribute(0x22, "printer-is-accepting-jobs", True)
        printer += attribute(0x45, "printer-uri-supported", "ipp://localhost/printers/teste") + attribute(0x23, "operations-supported", 2, 4, 5, 6, 8, 9, 10, 11)
        out, status = b"", 0
        if op in (0x4001, 0x4002, 0x0B):
            out = b"\x04" + printer
        elif op == 0x05:
            self.jobs[1] = [(t, n, v) for g, t, n, v in given if g == 2 or n in ("job-name", "requesting-user-name")]
            out = b"\x02" + attribute(0x21, "job-id", 1) + attribute(0x23, "job-state", 4) + attribute(0x45, "job-uri", "ipp://localhost/jobs/1")
        elif op == 0x06:
            self.document += document
            out = b"\x02" + attribute(0x21, "job-id", 1) + attribute(0x23, "job-state", 4)
        elif op == 0x09 and self.jobs:
            state = 7 if 0x08 in self.ops else 4
            out = b"\x02" + attribute(0x21, "job-id", 1) + attribute(0x23, "job-state", state)
            last = None
            for tag, name, value in self.jobs[1]:
                key = b"" if name == last else name.encode()
                out += bytes([tag]) + struct.pack(">H", len(key)) + key + struct.pack(">H", len(value)) + value
                last = name
        elif op == 0x0A:
            status = 0x0406
        elif op not in (0x08, 0x0C, 0x0D, 0x04):
            status = 0x0501
        head = struct.pack(">BBHI", 2, 0, status, number) + b"\x01" + attribute(0x47, "attributes-charset", "utf-8") + attribute(0x48, "attributes-natural-language", "en")
        return head + out + b"\x03"
