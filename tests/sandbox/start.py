"""start.py <settings.json> <arguments>...: the real launcher, with a pretend CUPS and pretend dialogs."""
import importlib.machinery, importlib.util, json, os, pathlib, subprocess, sys

here = pathlib.Path(__file__).resolve().parent
loader = importlib.machinery.SourceFileLoader("piduf_launcher", os.environ.get("PIDUF_LAUNCHER") or str(here.parents[1] / "launcher/piduf"))
sys.dont_write_bytecode = True
launcher = importlib.util.module_from_spec(importlib.util.spec_from_loader("piduf_launcher", loader))
loader.exec_module(launcher)
given = json.loads(pathlib.Path(sys.argv[1]).read_text())
launcher.CUPS = given["cups"]
launcher.QUEUES = given["queues"]
launcher.IPPTOOL = str(here / "ipptool")
# Never the real one: it would reach the scanners and cameras of this computer.
launcher.SCANIMAGE = given.get("scanimage", "/nonexistent/scanimage")


def dialog(*choices):
    pathlib.Path(given["asked"]).open("a").write(json.dumps(choices[0]) + "\n")
    return subprocess.CompletedProcess(choices[0], given["code"], given.get("picked", ""), "")


base = launcher.base


def with_tests(files, *folders):
    """The screen tests are visible to the program, and only to it."""
    seen = [] if folders or "screens" not in given else ["--ro-bind", given["screens"], "/tests"]
    for name in ("PIDUF_TEST", "PIDUF_SLOW") if seen else ():
        seen += ["--setenv", name, os.environ[name]]
    return base(files, *folders) + seen + (["--setenv", "QT_FORCE_STDERR_LOGGING", "1"] if seen else [])


launcher.dialog = dialog
launcher.base = with_tests
sys.argv = [sys.argv[0], *sys.argv[2:]]
sys.exit(launcher.main())
