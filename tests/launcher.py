"""Which program the launcher starts: the package's from /usr/bin, the user's own from anywhere else."""
import importlib.machinery, importlib.util, os, pathlib, sys, tempfile

sys.dont_write_bytecode = True
source = pathlib.Path(__file__).resolve().parent.parent / "launcher/piduf"
bad = []


def load(path):
    loader = importlib.machinery.SourceFileLoader("piduf_launcher", str(path))
    module = importlib.util.module_from_spec(importlib.util.spec_from_loader("piduf_launcher", loader))
    loader.exec_module(module)
    return module


def check(name, got, wanted):
    print(("ok      " if got == wanted else "FAILED  ") + name + ("" if got == wanted else f"  [{got}]"))
    if got != wanted:
        bad.append(name)


def refused(work):
    try:
        work()
    except SystemExit as e:
        return "--app" in str(e)
    return False


Path = pathlib.Path
packaged, system = Path("/usr/libexec/piduf/piduf"), Path("/usr/bin")
with tempfile.TemporaryDirectory() as folder:
    home = Path(folder).resolve()
    (home / ".local/bin").mkdir(parents=True)
    (home / ".local/lib/piduf").mkdir(parents=True)
    (home / ".local/lib/piduf/piduf").write_text("the user's own")
    (home / ".local/bin/piduf").write_bytes(source.read_bytes())
    (home / "link").symlink_to(home / ".local/bin/piduf")
    own = home / ".local/lib/piduf/piduf"
    os.environ |= {"HOME": folder, "XDG_DATA_HOME": folder, "PIDUF_APP": str(own), "PATH": str(home / ".local/bin"), "PYTHONPATH": folder}
    launcher = load(home / ".local/bin/piduf")
    check("the package starts its own program, whatever the environment and home say", launcher.find_program(system, ["a.pdf"]), (packaged, ["a.pdf"]))
    check("the package takes no other program", refused(lambda: launcher.find_program(system, ["--app", str(own)])), True)
    check("--app later on is a file name", launcher.find_program(system, ["a.pdf", "--app"]), (packaged, ["a.pdf", "--app"]))
    check("a per-user install starts the program next to it", launcher.find_program(launcher.HERE, ["a.pdf"]), (own, ["a.pdf"]))
    check("also through a link", load(home / "link").HERE, home / ".local/bin")
    check("tests can choose the program", launcher.find_program(launcher.HERE, ["--app", str(own), "a.pdf"]), (own, ["a.pdf"]))
    check("the environment cannot load Python code first", source.read_text().splitlines()[0], "#!/usr/bin/python3 -I")
print("launcher: " + ("FAILED" if bad else "PASSED"))
sys.exit(1 if bad else 0)
