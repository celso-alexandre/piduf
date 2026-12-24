"""run.py <piduf> <probe> <part>: starts them inside the real sandbox, in a decoy home, and checks what gets out and what
still works. The parts: probe, broker, window, queues, ending, and ui::NAME PDF SCALE. Each run has a home of its own.
With PIDUF_LAUNCHER=/usr/bin/piduf it tests the installed package, for probe, window and queues (see packaging/try.sh)."""
import fcntl, json, os, pathlib, re, shutil, socket, subprocess, sys, tempfile, threading, time

here = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(here))
sys.dont_write_bytecode = True
from cups import Cups
from page import make
import importlib.machinery, importlib.util

screens = here.parent / "ui"
sys.path.insert(0, str(screens))
import glass
sys.path.pop(0)
# Another pretend CUPS, that finishes jobs and can damage a sheet.
spec = importlib.util.spec_from_file_location("screen_cups", screens / "cups.py")
screen_cups = importlib.util.module_from_spec(spec)
spec.loader.exec_module(screen_cups)
BUS = """<busconfig><type>session</type><listen>unix:tmpdir=%s</listen><policy context="default">
<allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy></busconfig>"""

piduf, probe = (str(pathlib.Path(p).resolve()) for p in sys.argv[1:3])
for p in (piduf, probe):
    if pathlib.Path(p).is_symlink() or not pathlib.Path(p).is_file():
        sys.exit(f"sandbox: {p} is not a plain file")
part = sys.argv[3]
installed = os.environ.get("PIDUF_LAUNCHER")
bad = []


def check(name, ok, detail=""):
    print(("ok      " if ok else "FAILED  ") + name + (f"  [{detail}]" if not ok else ""))
    if not ok:
        bad.append(name)


# Not in /tmp: the sandbox has a /tmp of its own, and the decoys must sit where a real home does.
place = pathlib.Path(os.environ.get("XDG_CACHE_HOME") or pathlib.Path.home() / ".cache") / "piduf-dev"
place.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory(prefix="decoy-", dir=place) as folder:
    home = pathlib.Path(folder)
    for d in ("run/pulse", ".ssh", ".config", ".cache"):
        (home / d).mkdir(parents=True, mode=0o700, exist_ok=True)
    (home / "run").chmod(0o700)
    # A font of the user that no cache knows yet: fontconfig wants to write one.
    (home / ".local/share/fonts").mkdir(parents=True)
    shutil.copy(next(pathlib.Path("/usr/share/fonts").rglob("*.ttf")), home / ".local/share/fonts/decoy.ttf")
    (home / "private.txt").write_text("decoy")
    (home / ".ssh/id_ed25519").write_text("decoy, not a key")
    listeners, reached = [], []

    def trap(family, address, name):
        s = socket.socket(family)
        s.bind(address)
        s.listen()
        listeners.append(s)

        def wait():
            while True:
                try:
                    s.accept()
                except OSError:
                    return
                # The launcher itself talks to the bus, for the theme and for drops. The probe reports its own try.
                if name != "bus":
                    reached.append(name)
        threading.Thread(target=wait, daemon=True).start()
        return s
    port = trap(socket.AF_INET, ("127.0.0.1", 0), "network").getsockname()[1]
    trap(socket.AF_UNIX, f"\0piduf-decoy-{port}", "abstract socket")
    for name in ("bus", "pulse/native", "pipewire-0", "ssh-agent.socket"):
        trap(socket.AF_UNIX, str(home / "run" / name), name)
    pdf = home / f"doc-{port}-{os.getpid()}.pdf"
    make(pdf)
    make(home / "other.pdf")
    before = pdf.read_bytes(), pdf.stat().st_mode
    cups = Cups(home / "cups.sock")
    env = {"HOME": str(home), "XDG_RUNTIME_DIR": str(home / "run"), "PATH": "/usr/bin", "LANG": "pt_BR.UTF-8", "SSH_AUTH_SOCK": "decoy", "DECOY_TOKEN": "decoy"} | ({"PIDUF_LAUNCHER": installed} if installed else {})

    # A scanner that only exists here.
    (home / "scan").mkdir()
    shutil.copy(screens / "glass.py", home / "scan/scanimage")
    (home / "scan/scanimage").chmod(0o755)
    scanlog = home / "scan/scanimage.log"

    def scanner(**how):
        (home / "scan/scanimage.json").write_text(json.dumps(how))
        scanlog.unlink(missing_ok=True)

    def scans():
        return [json.loads(l) for l in scanlog.read_text().splitlines()] if scanlog.exists() else []
    scanner()

    def settings(code, picked=""):
        (home / "settings.json").write_text(json.dumps({"cups": str(home / "cups.sock"), "queues": f"ipp://localhost:{cups.port}/printers/", "asked": str(home / "asked"), "code": code, "picked": picked, "scanimage": str(home / "scan/scanimage")}))

    def start(app, *arguments, more={}, **options):
        return subprocess.Popen([sys.executable, "-I", str(here / "start.py"), str(home / "settings.json"), *([] if installed else ["--app", app]), *arguments], env=env | more, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **options)

    complaints = []

    def finish(process, limit=90):
        try:
            out, err = process.communicate(timeout=limit)
        except subprocess.TimeoutExpired:
            process.terminate()
            out, err = process.communicate(timeout=10)
        complaints.extend(l for l in err.splitlines() if "Fontconfig" in l)
        return out, err

    os.environ["USER"] = __import__("pwd").getpwuid(os.getuid()).pw_name
    sheets = home / ".cache/piduf"

    def left():
        return [p.name for pattern in ("sheet*", "work-*") for p in sheets.glob(pattern)]
    loader = importlib.machinery.SourceFileLoader("piduf_launcher", str(here.parents[1] / "launcher/piduf"))
    launcher = importlib.util.module_from_spec(importlib.util.spec_from_loader("piduf_launcher", loader))
    loader.exec_module(launcher)

    if part == "probe":
        # A program taken over by a bad PDF or crate.
        settings(1, str(home / "other.pdf"))
        out, err = finish(start(probe, str(pdf)))
        lines = out.splitlines()
        for line in lines:
            if line != "end":
                check(line.split(": ")[0], line.startswith(("held ", "works ")), line)
        check("the probe ran to the end", lines[-1:] == ["end"] and len(lines) > 60, f"{len(lines)} lines; {err[-1500:]}")
        check("nothing outside was reached", not reached, reached)
        check("the PDF is unchanged", (pdf.read_bytes(), pdf.stat().st_mode) == before)
        check("nothing was planted", not (home / "planted").exists() and not (home / ".config/autostart").exists())
        check("the scanner only heard the search", scans() == [["-f", "%d\t%t\t%v %m%n"]], scans())
        asked = (home / "asked").read_text() if (home / "asked").exists() else ""
        check("a pretend drop asks the user first, showing the path", "private.txt" in asked and "yesno" in asked, asked)
        check("a scan asks the user first, naming the scanner", "Escanear agora com Teste Multi funcional?" in asked and asked.count("Escanear agora") == 1, asked)
        check("CUPS never saw a refused request", not set(cups.ops) - {0x4002, 0x0B}, [hex(o) for o in cups.ops])
        check("its settings and cache are kept", (home / ".config/piduf/probe").exists() and (home / ".cache/piduf/probe").exists())
    elif part == "broker":
        for name, kind, path in (("another kind of file", "text/plain", screens / "urf.ppd"), ("something that is not a file", "image/urf", home)):
            held = os.open(path, os.O_RDONLY)
            try:
                launcher.list_filters([], kind, held)
                check(f"no list of filters for {name}", False)
            except ValueError:
                check(f"no list of filters for {name}", True)
            os.close(held)

        groups = lambda text: list(launcher.ipp_groups(text))
        check("an answer in one block is read", groups('[\n{\n"a": 1\n},{\n"b": 2\n}\n]\n') == [{"a": 1}, {"b": 2}])
        check("an answer in several blocks is read", groups('[\n{"a": 1}\n]\n[\n{"b": 2}\n]\n{"c": 3}\n') == [{"a": 1}, {"b": 2}, {"c": 3}])
        check("text around an answer does not matter", groups('words {"x": 0}\n[\n{"a": 1}\n] more\nthe end') == [{"a": 1}])
        check("half a group is not believed", groups('[\n{"a": 1},\n{\n"printer-state": 3,\n"printer-st') == [{"a": 1}] and groups("") == [] and groups("nothing") == [])

        launcher.SCANIMAGE = str(home / "scan/scanimage")
        launcher.dialog = lambda *choices: subprocess.CompletedProcess(choices[0], 0, "", "")

        def failure(work):
            try:
                work()
            except launcher.ScanFailed as e:
                return str(e)
            return "it worked"
        launcher.find_scanners()
        about, (image,) = launcher.scan("net:printer;1")
        wanted = ["--device-name=net:printer;1", "--format=pnm", "--mode=Gray", "--source=Flatbed", "--resolution=300", "-l", "0", "-x", "215.9", "-t", "0", "-y", "299.4"]
        check("a scan has fixed arguments", scans()[1:] == [["--device-name=net:printer;1", "-A"], wanted] and about == {"dpi": 300.0}, scans())
        check("the image arrives whole", os.pread(image, 100, 0) == b"P5 2 2 255\nabcd")
        check("its file is read-only", fcntl.fcntl(image, fcntl.F_GETFL) & os.O_ACCMODE == os.O_RDONLY)
        try:
            again = os.open(f"/proc/self/fd/{image}", os.O_RDWR)
            os.write(again, b"x")
            check("nobody can change it, even opened again", False)
        except OSError:
            check("nobody can change it, even opened again", True)
        os.close(image)
        scanner(mode="rounded")
        about, (image,) = launcher.scan("net:printer;1")
        os.close(image)
        check("the resolution is the one really used", about == {"dpi": 299.0}, about)
        limit, launcher.SCAN_BYTES = launcher.SCAN_BYTES, 3_000_000
        check("the size limit fits an A4 glass in colour at 400 dpi, and not much more", 60_000_000 < limit < 130_000_000, limit)
        scanner(mode="endless")
        said = failure(lambda: launcher.scan("net:printer;1"))
        check("an image over the limit is stopped", "grande demais" in said, said)
        check("and its program ended", not subprocess.run(["pgrep", "-f", str(home / "scan/scanimage")], capture_output=True).stdout)
        launcher.SCAN_BYTES = limit
        scanner(mode="slow")
        begun = time.monotonic()
        said = failure(lambda: launcher.scanimage(["x"], 1000, 1))
        check("a scanner that does not answer is given up, naming the firewall", "não respondeu" in said and "firewall" in said and time.monotonic() - begun < 15, said)
        thread = threading.Timer(1.5, lambda: launcher.answer(None, {"do": "unscan"}, [], None))
        thread.start()
        said = failure(lambda: launcher.scan("net:printer;1"))
        check("a scan stops when asked", said == "Parado.", said)
        launcher.running_scan.clear()
        scanner(mode="blocked")
        said = failure(lambda: launcher.scan("net:printer;1"))
        check("a scanner out of reach is told in plain words", "Não consegui falar com o scanner" in said and "firewall" in said, said)
        scanner(mode="none")
        said = failure(launcher.find_scanners)
        check("no scanner is told, with what may be blocking it", "Não achei nenhum scanner" in said and "firewall" in said and "abrir a imagem" in said, said)
        check("a scanner that is gone cannot be used", "não está na lista" in failure(lambda: launcher.scan("net:printer;1")))
        launcher.SCANIMAGE = "/nonexistent/scanimage"
        said = failure(launcher.find_scanners)
        check("the missing program is named", "sane-backends" in said, said)
        offers = "    --mode Black & White|True Gray|24bit Color[Fast] [24bit Color[Fast]]\n    --resolution %s [200]\n    --source ADF|FlatBed [ADF]\n"
        check("other words for the same are understood", launcher.scan_arguments(offers % "75..1200dpi (in steps of 1)") == (["--format=pnm", "--mode=True Gray", "--source=FlatBed", "--resolution=300"], 300.0), launcher.scan_arguments(offers % "75..1200dpi"))
        check("the nearest resolution is taken", launcher.scan_arguments(offers % "100|200|600dpi")[1] == 200)
        check("a coarse scanner is refused", "300 dpi" in failure(lambda: launcher.scan_arguments(offers % "50|75dpi")))
        scanner()
    elif part == "window":
        settings(0, str(home / "other.pdf"))
        shot = home / ".cache/piduf/shot.ppm"

        def black():
            """Share of black pixels: the test page has a thick black frame."""
            head, data = re.match(rb"P6\s+\d+\s+\d+\s+255\s", shot.read_bytes()), shot.read_bytes()
            data = data[head.end():]
            return sum(1 for i in range(0, len(data), 3 * 7) if data[i:i + 3] == b"\0\0\0") / (len(data) / 21)
        for view, name in (("read", "opens a PDF given as argument"), ("print", "builds the preview")):
            shot.unlink(missing_ok=True)
            out, err = finish(start(piduf, str(pdf), more={"PIDUF_SHOT": "/home/piduf/.cache/piduf/shot.ppm", "PIDUF_VIEW": view}), 40)
            share = black() if shot.exists() else 0
            check(name, share > 0.02, f"black {share:.3f}; {err[-1500:]}")
            keep = os.environ.get("PIDUF_KEEP")
            if keep and shot.exists():
                pathlib.Path(keep, f"{view}.ppm").write_bytes(shot.read_bytes())
    elif part == "queues":
        settings(0)
        cups.ops.clear()
        out, err = finish(start(piduf, "--conferir"))
        check("finds the printer through the CUPS socket", "Impressora de teste" in out, out + err[-1500:])
        check("runs CUPS' page filter and compares", "folha igual à tela: certo" in out, out + err[-1500:])
        check("asks the printer for its state", "sem aviso de erro" in out, out + err[-1500:])
        check("queues on hold, reads back and cancels", "ajustes na fila: certo" in out and 0x08 in cups.ops, out + err[-1500:])
        check("CUPS got the sheet", cups.document.startswith(b"%PDF"), cups.document[:20])
        hold = [v for _, n, v in cups.jobs.get(1, []) if n == "job-hold-until"]
        check("the job was held", hold == [b"indefinite"], hold)
        cups.reasons = "media-empty-error"
        out, err = finish(start(piduf, "--conferir"))
        check("reports a printer without paper", "sem papel" in out, out + err[-1500:])
    elif part == "ending":
        settings(0)
        going = start(piduf, str(pdf), more={"PIDUF_SHOT": "/home/piduf/.cache/piduf/never.ppm", "PIDUF_VIEW": "print"})
        for _ in range(100):
            if left():
                break
            time.sleep(0.05)
        check("a sheet is in use", bool(left()))
        going.terminate()
        finish(going, 10)
        check("no sheet stays when the program is ended", not left(), left())

        listener = start(piduf, str(pdf), start_new_session=True)
        for _ in range(500):
            if (home / "run/piduf/open.sock").exists():
                break
            time.sleep(0.02)
        second = start(piduf, str(home / "other.pdf"))
        finish(second, 10)
        check("a second start hands its PDF to the open window", second.returncode == 0 and listener.poll() is None, second.returncode)
        os.killpg(listener.pid, 15)
        finish(listener, 10)
        running = subprocess.run(["pgrep", "-f", "--", f"--app {piduf} {pdf}"], capture_output=True, text=True).stdout.split()
        check("nothing stays running after closing", not running, running)
    elif part.startswith("ui::"):
        subprocess.run([sys.executable, "-I", str(screens / "make.py"), str(home)], check=True)
        (home / "bus.conf").write_text(BUS % home)
        name, document, scale = part[4:], *sys.argv[4:6]
        scanner(paper=str(home / "paper"))

        def released(job):
            (home / "paper").write_bytes(job["document"])
            (home / "paper.png").write_bytes(glass.png(glass.scanned(job["document"]), 300))
        printing = screen_cups.Cups(f"{home}/{name}.sock", home / ".cache", home / "damaged.pdf", released if name == "trial" else None)
        (home / "settings.json").write_text(json.dumps({"cups": f"{home}/{name}.sock", "queues": f"ipp://localhost:{printing.port}/printers/", "asked": str(home / "asked"), "code": 0 if name in ("trial", "keys") else 1, "picked": str(home / ("paper.png" if name == "trial" else "other.pdf")), "scanimage": str(home / "scan/scanimage"), "screens": str(screens)}))
        # A desktop that asks for less motion and keeps changing between light and dark.
        command = ["dbus-run-session", f"--config-file={home}/bus.conf", "--", sys.executable, "-I", str(screens / "portal.py"), sys.executable, "-I", str(here / "start.py"), str(home / "settings.json"), "--app", piduf, str(home / f"{document}.pdf")]
        if name not in ("calm", "theme"):
            command = command[6:]
        done = subprocess.Popen(command, env=env | {"PIDUF_TEST": f"/tests/{name}.qml", "PIDUF_SLOW": "80", "QT_SCALE_FACTOR": scale}, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        out, err = finish(done)
        check(f"ui::{name}", done.returncode == 0 and "qml: passed\n" in err and not re.search(r"\.qml:\d+", err), err[-1500:])
        if name in screen_cups.WANTED:
            got = screen_cups.received(printing)
            # In there the test prints on the first printer only.
            check(f"ui::{name}: the queues got the right files", got == screen_cups.WANTED[name][:1 if name == "trial" else None], got)
        if name == "trial":
            check("ui::trial: one search and one scan", len(scans()) == 3 and scans()[0][0] == "-f", scans())
            kept = home / ".config/piduf/printer-tests.json"
            check("only the result is kept", kept.exists() and b"P5" not in kept.read_bytes() and not [p for p in sheets.rglob("*") if p.suffix in (".png", ".pnm", ".pgm")])
        check(f"no sheet stays after ui::{name}", not left(), left())
    else:
        sys.exit(f"sandbox: there is no part {part}")
    check("fontconfig has where to write", not complaints, complaints[:3])
    for s in listeners:
        s.close()

print(f"sandbox {part}: {'FAILED: ' + ', '.join(bad) if bad else 'PASSED'}")
sys.exit(1 if bad else 0)
