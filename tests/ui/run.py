"""Runs one screen test, or takes one picture, away from the user's files, queues and desktop bus:

run.py <folder> <program> test <name> <display scale> <pdf>
run.py <folder> <program> shot <view> 1 <pdf>

It fails if the test does, if QML complains, or if a preview sheet stays in the cache."""
import os, re, subprocess, sys, tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.dont_write_bytecode = True
from cups import Cups, WANTED, received
from glass import png, scanned

BUS = """<busconfig><type>session</type><listen>unix:tmpdir=%s</listen><policy context="default">
<allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy></busconfig>"""


def glasses(folder):
    """Scans of each page that trial.qml prints: right, small, and lying on the glass."""
    def released(job):
        for name, how in (("right", {}), ("small", {"scale": 0.97}), ("lying", {"lying": True})):
            Path(folder, f"{name}.png").write_bytes(png(scanned(job["document"], **how), 300))
    return released


def main():
    folder, program, kind, name, scale, pdf = sys.argv[1:]
    out = Path(folder).resolve()
    known = sorted(p.stem for p in out.glob("*.pdf"))
    if pdf not in known:
        sys.exit(f"{kind} ui::{name}: there is no {pdf}.pdf in {out}. make.py wrote: {', '.join(known) or 'nothing'}")
    if kind == "test" and not (HERE / f"{name}.qml").is_file():
        sys.exit(f"there is no screen test {name}: " + ", ".join(sorted(p.stem for p in HERE.glob("*.qml") if p.stem != "Steps")))
    with tempfile.TemporaryDirectory(prefix="piduf-test-") as temp:
        for d in ("cache", "config", "data"):
            os.mkdir(f"{temp}/{d}")
        os.environ["USER"] = "teste"
        cups = Cups(f"{temp}/cups", f"{temp}/cache", out / "damaged.pdf", glasses(temp) if name == "trial" else None)
        # Its own CUPS settings too: a client.conf of the user could name another server.
        env = os.environ | {
            "QT_QPA_PLATFORM": "offscreen", "QT_QUICK_BACKEND": "software", "QT_FORCE_STDERR_LOGGING": "1", "QT_SCALE_FACTOR": scale,
            "XDG_CACHE_HOME": f"{temp}/cache", "XDG_CONFIG_HOME": f"{temp}/config", "XDG_DATA_HOME": f"{temp}/data", "TMPDIR": temp,
            "CUPS_SERVER": f"{temp}/cups", "DBUS_SESSION_BUS_ADDRESS": f"unix:path={temp}/none",
        }
        if name == "trial":
            # The test finds the scans next to the PDF.
            Path(f"{temp}/{pdf}.pdf").write_bytes((out / f"{pdf}.pdf").read_bytes())
        command = [program, str((Path(temp) if name == "trial" else out) / f"{pdf}.pdf")]
        if kind == "test":
            env |= {"PIDUF_SLOW": "80", "PIDUF_TEST": str(HERE / f"{name}.qml")}
        else:
            env |= {"PIDUF_SHOT": str(out / f"{name}.png"), "PIDUF_VIEW": name}
        if name in ("calm", "theme"):
            env["QT_QPA_PLATFORMTHEME"] = "xdgdesktopportal"
            Path(f"{temp}/bus.conf").write_text(BUS % temp)
            command = ["dbus-run-session", f"--config-file={temp}/bus.conf", "--", sys.executable, "-I", str(HERE / "portal.py")] + command
        try:
            done = subprocess.run(command, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=90)
            code, log = done.returncode, done.stdout.decode(errors="replace")
        except subprocess.TimeoutExpired as e:
            code, log = 1, (e.stdout or b"").decode(errors="replace") + "\nstopped after 90 seconds"
        left = [p.name for p in Path(f"{temp}/cache").glob("piduf/*") if p.name.startswith(("sheet", "work-"))]
    (out / f"{kind}-{name}-{scale}.log").write_text(log)
    wrong = []
    if code or (kind == "test" and "qml: passed\n" not in log):
        wrong.append("it did not pass")
    if re.search(r"\.qml:\d+", log):
        wrong.append("QML complains")
    if kind == "test" and name in WANTED and received(cups) != WANTED[name]:
        wrong.append(f"the queues got {received(cups)}")
    if left:
        wrong.append("sheets left in the cache: " + " ".join(left))
    if kind == "test" or wrong:
        print(f"{kind} ui::{name} x{scale} ... " + ("FAILED: " + ", ".join(wrong) + "\n" + log if wrong else "ok"), flush=True)
    return 1 if wrong else 0


sys.exit(main())
