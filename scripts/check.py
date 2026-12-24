"""check.py test|check [names]: runs the tests side by side. ./dev calls it; it never runs crate code itself.

test    what the changed files can affect, and a small core that always runs
check   everything that has not passed yet on exactly these sources and tools
names   only these, such as ui::turn or unit; a name without :: may be part of one. --list shows all.

What passed is written in .dev/passed, which code in the container cannot see. A pass counts for `check` only with
the same hash of every source file and of the installed programs, and for `test` with the same files that the
test depends on. A failure is told at once, and the rest goes on.
"""
import argparse, fnmatch, hashlib, json, os, pathlib, re, shutil, subprocess, sys, threading, time

ROOT = pathlib.Path(__file__).resolve().parent.parent
PASSED, LOGS, BUILT = ROOT / ".dev/passed", ROOT / ".dev/logs", ROOT / ".dev/build"
SLOTS = int(os.environ.get("PIDUF_CPUS", 8))

# --- what each test depends on

TEST_ONLY = ["src/corpus.rs", "src/*_tests.rs", "src/scantest.rs"]
PROGRAM = ["Cargo.toml", "Cargo.lock", ".tool-versions", "build.rs", "cpp/*", "icons/*", "qml/*", "src/*"]
# Only the printer test uses these.
TRIAL = ["src/measure.rs", "src/scanner.rs", "src/testpage.rs", "src/trial.rs", "src/verified.rs", "qml/TestView.qml", "qml/Glass.qml"]
SCREEN = ["tests/ui/Steps.qml", "tests/ui/run.py", "tests/ui/cups.py", "tests/ui/make.py", "tests/ui/portal.py", "tests/ui/*.ppd", "scripts/inside.sh", "dev"]
SANDBOX = ["launcher/*", "tests/sandbox/*", "tests/ui/glass.py"]
CORE = ["sandbox::ui::keys", "sandbox::ui::print", "unit::core", "launcher"]


def words(text):
    return [line.split() for line in text.strip().splitlines()]


# Screen test, PDF, scale. In the sandbox, the strictest place; it runs outside too only where that is another way
# through the program: images from a file, and the desktop asked without the launcher. back and zoom open files by name.
INSIDE = words("""
print many 1\npixels pattern 1\npixels pattern 1.25\ndoubt doubt 1\nturn turn 1\ncalm turn 1\ntheme pattern 1\nbars pattern 1\nbars pattern 1.25
pages pages 1\nnone pattern 1\ntrial pattern 1\nicons pattern 1\nicons pattern 1.25\nkeys sample 1\nqr pattern 1\nqr pattern 1.25\nflash pattern 1\nstuck pattern 1""")
OUTSIDE = words("calm turn 1\ntheme pattern 1\ntrial pattern 1\nkeys sample 1\nback pages 1\nzoom pattern 1")
SHOTS = {"print-doubt": "doubt"} | dict.fromkeys("""read print print-range print-more print-stop print-fit queue find zoom none read-dark print-dark narrow print-narrow
print-turn print-check print-differs test-start test-stopped test-place test-again test-scan test-choose test-ask test-ok test-position test-wrong test-lost test-none
test-start-dark test-place-dark test-wrong-dark test-lost-dark test-place-narrow test-wrong-narrow test-lost-narrow test-line-never test-line-verified test-line-position
test-line-changed test-line-wrong test-line-position-dark test-line-position-narrow""".split(), "sample")


class Part:
    def __init__(self, name, command, inputs, without=(), slots=1, needs=(), about=10):
        self.name, self.command, self.inputs, self.without, self.slots, self.needs, self.about = name, command, list(inputs), list(without), slots, needs, about


def inside(*command):
    return ["./dev", "inside", *command]


def parts():
    out = [
        Part("program", inside("bash", "-c", "cargo build --release --locked --offline --quiet && rustc --edition 2024 -O -o target/probe tests/sandbox/probe.rs && sh scripts/private.sh target/release/piduf"),
             PROGRAM + ["tests/sandbox/probe.rs", "scripts/private.sh", "scripts/inside.sh", "dev"], TEST_ONLY, slots=4, about=60),
        Part("unit-tests", inside("bash", "scripts/unit.sh"), PROGRAM + ["tests/ui/*.ppd", "scripts/unit.sh", "scripts/inside.sh", "dev"], ["qml/*"], slots=4, about=70),
        Part("limits", ["./dev", "limits"], ["dev", "scripts/limits.sh", "scripts/inside.sh"], about=1),
        Part("launcher", ["python3", "-I", "tests/launcher.py"], ["launcher/*", "tests/launcher.py"], about=1),
    ]
    unit = lambda name, more, inputs, without=(), slots=3, about=20: Part(name, inside("target/unit", "--test-threads", str(slots), *more), inputs, without, slots, ("unit-tests",), about)
    rust = ["Cargo.toml", "Cargo.lock", ".tool-versions", "src/*", "tests/ui/*.ppd", "scripts/unit.sh"]
    out += [
        unit("unit::core", ["sheet::", "guard::"], rust, TRIAL + TEST_ONLY, 2, 5),
        unit("unit::trial", ["scantest::", "testpage::", "verified::", "scanner::", "jpeg::", "facts::"], rust + ["tests/corpus/pdf/image-*.pdf"], ["src/corpus.rs", "src/pixels_tests.rs", "src/bridge.rs", "src/entry.rs"]),
        unit("unit::rest", [a for m in ("scantest::", "testpage::", "verified::", "scanner::", "jpeg::", "facts::", "sheet::", "guard::", "corpus::") for a in ("--skip", m)], rust, ["src/scantest.rs", "src/corpus.rs", *TRIAL[:5]]),
        unit("corpus", ["corpus::"], rust + ["tests/corpus/*"], [*TRIAL[:5], "src/scantest.rs", "src/pixels_tests.rs", "src/bridge.rs"], 4, 40),
    ]
    for name, pdf, scale in INSIDE:
        label = f"sandbox::ui::{name}" + (f"@{scale}" if scale != "1" else "")
        out.append(Part(label, ["python3", "-I", "tests/sandbox/run.py", str(BUILT / "piduf"), str(BUILT / "probe"), f"ui::{name}", pdf, scale],
                        PROGRAM + SCREEN + SANDBOX + [f"tests/ui/{name}.qml"], TEST_ONLY + ([] if name == "trial" else TRIAL), needs=("program",), about={"pixels": 12, "turn": 11, "trial": 12}.get(name, 6)))
    for name in ("window", "queues", "ending"):
        out.append(Part(f"sandbox::{name}", ["python3", "-I", "tests/sandbox/run.py", str(BUILT / "piduf"), str(BUILT / "probe"), name],
                        PROGRAM + SANDBOX + ["tests/ui/*.ppd", "tests/ui/cups.py"], TEST_ONLY + TRIAL, needs=("program",), about=8))
    for name in ("probe", "broker"):
        out.append(Part(f"sandbox::{name}", ["python3", "-I", "tests/sandbox/run.py", str(BUILT / "piduf"), str(BUILT / "probe"), name],
                        ["launcher/*", "tests/sandbox/*", "tests/ui/*.ppd", "tests/ui/glass.py", "tests/ui/cups.py"], needs=("program",), about=8))
    for name, pdf, scale in OUTSIDE:
        out.append(Part(f"ui::{name}", inside("bash", "scripts/screens.sh", "test", f"{name}:{scale}:{pdf}"), PROGRAM + SCREEN + ["tests/ui/glass.py", f"tests/ui/{name}.qml"], TEST_ONLY + ([] if name == "trial" else TRIAL), needs=("program",), about=9))
    for group, chosen, without in (("print", [s for s in SHOTS if not s.startswith("test-")], TRIAL), ("test", [s for s in SHOTS if s.startswith("test-")], [])):
        for i in range(2):
            out.append(Part(f"pictures::{group}-{i + 1}", inside("bash", "scripts/screens.sh", "shot", *(f"{s}:1:{SHOTS[s]}" for s in chosen[i::2])), ["qml/*", "cpp/*", "build.rs", "scripts/screens.sh", *SCREEN], without, 2, ("program",), 15))
    return {p.name: p for p in out}


# --- what already passed

def sources():
    listed = subprocess.run(["git", "ls-files", "-z", "-co", "--exclude-standard"], cwd=ROOT, capture_output=True, check=True).stdout if (ROOT / ".git").exists() else None
    names = [os.fsdecode(n) for n in listed.split(b"\0") if n] if listed is not None else [str(p.relative_to(ROOT)) for p in ROOT.rglob("*") if p.is_file() and p.relative_to(ROOT).parts[0] not in ("target", ".dev")]
    return {n: hashlib.sha256((ROOT / n).read_bytes() + str((ROOT / n).stat().st_mode & 0o111).encode()).hexdigest() for n in sorted(set(names)) if (ROOT / n).is_file()}


def tools():
    """Every installed program and library, because the tests use the computer's own."""
    done = subprocess.run(["rpm", "-qa", "--qf", "%{NAME} %{VERSION} %{RELEASE} %{ARCH} %{SHA256HEADER}\n"], capture_output=True, check=True).stdout
    return hashlib.sha256(b"\n".join(sorted(done.splitlines())) + os.uname().release.encode()).hexdigest()


def digest(files, *more):
    return hashlib.sha256(json.dumps([files, *more], sort_keys=True).encode()).hexdigest()


def matching(files, patterns, without=()):
    hit = lambda n, patterns: any(fnmatch.fnmatchcase(n, p) for p in patterns)
    return {n: h for n, h in files.items() if hit(n, patterns) and not hit(n, without)}


def keys(part, files, installed):
    return {"all": digest(files, installed, part.command), "own": digest(matching(files, part.inputs, part.without), installed, part.command)}


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() and not path.is_symlink() else None


def stamp(name):
    try:
        return json.loads((PASSED / f"{name}.json").read_text())
    except (OSError, ValueError):
        return {}


def passed(part, key, kind):
    """Only what was made then, still untouched, counts for a build."""
    before = stamp(part.name)
    return before.get(kind) == key[kind] and all(sha(ROOT / f) == h for f, h in before.get("made", {}).items())


# --- running

def finish(part):
    """The program goes where no code in the container can change it."""
    made = {"program": [("target/release/piduf", "piduf"), ("target/probe", "probe")], "unit-tests": [("target/unit", None)]}.get(part.name, [])
    out = {}
    for source, copy in made:
        if not (ROOT / source).is_file() or (ROOT / source).is_symlink() or (ROOT / source).parent.is_symlink():
            raise ValueError(f"{source} is not a plain file")
        out[source] = sha(ROOT / source)
        if copy:
            BUILT.mkdir(parents=True, exist_ok=True)
            (BUILT / copy).unlink(missing_ok=True)
            shutil.copy(ROOT / source, BUILT / copy)
            out[f".dev/build/{copy}"] = sha(BUILT / copy)
            if out[f".dev/build/{copy}"] != out[source]:
                raise ValueError(f"{source} changed while it was copied")
    return out


def run(chosen, key, say):
    """Longest first, within the slots. Returns the names that did not pass."""
    waiting, going, bad, over = sorted(chosen, key=lambda p: -p.about), {}, [], set()
    change, free = threading.Condition(), SLOTS
    times = {}

    def work(part):
        nonlocal free
        begun, log = time.monotonic(), LOGS / (part.name.replace("::", "-") + ".log")
        try:
            with log.open("wb") as f:
                code = subprocess.run(["nice", *part.command], cwd=ROOT, stdin=subprocess.DEVNULL, stdout=f, stderr=subprocess.STDOUT, env=os.environ | {"PIDUF_CPUS": str(part.slots)}).returncode
            made = {} if code else finish(part)
        except (OSError, ValueError) as e:
            code, made = 1, {}
            with log.open("a") as f:
                f.write(f"\ncheck: {e}\n")
        with change:
            times[part.name] = time.monotonic() - begun
            if code:
                bad.append(part.name)
                lines = [l for l in log.read_text(errors="replace").splitlines() if "piduf@" not in l]
                signs = [l for l in lines if re.search(r"FAILED|panicked|^error|^\w+: |not a plain", l)] or lines
                say(f"FAILED  {part.name}   again: ./dev test {part.name}   all of it: {log.relative_to(ROOT)}\n" + "\n".join("    " + l[:300] for l in signs[-12:]))
            else:
                (PASSED / f"{part.name}.json").write_text(json.dumps(key[part.name] | {"made": made, "seconds": round(times[part.name], 1)}))
                say(f"ok      {part.name}  {times[part.name]:.1f} s")
            over.add(part.name)
            del going[part.name]
            free += part.slots
            change.notify()
    with change:
        while waiting or going:
            for part in list(waiting):
                if any(n in bad for n in part.needs):
                    waiting.remove(part)
                    bad.append(part.name)
                    say(f"NOT RUN {part.name}, because of {', '.join(n for n in part.needs if n in bad)}")
                elif part.slots <= free and not any(n in going or n in {w.name for w in waiting} for n in part.needs):
                    waiting.remove(part)
                    free -= part.slots
                    going[part.name] = threading.Thread(target=work, args=(part,))
                    going[part.name].start()
            if going:
                change.wait()
    return bad, times


def main():
    a = argparse.ArgumentParser()
    a.add_argument("mode", choices=["test", "check"])
    a.add_argument("names", nargs="*")
    a.add_argument("--list", action="store_true")
    a.add_argument("--again", action="store_true", help="also what already passed")
    o = a.parse_args()
    all_parts = parts()
    if o.list:
        print("\n".join(all_parts))
        return 0
    begun = time.monotonic()
    for d in (PASSED, LOGS):
        d.mkdir(parents=True, exist_ok=True)
    files, installed = sources(), tools()
    key = {n: keys(p, files, installed) for n, p in all_parts.items()}
    kind = "all" if o.mode == "check" else "own"
    if o.names:
        exact = [n for n in o.names if n in all_parts]
        chosen = exact + [n for n in all_parts for w in o.names if w not in all_parts and w in n]
        lost = [w for w in o.names if not any(w in n for n in all_parts)]
        if lost:
            sys.exit(f"check: no test is called {', '.join(lost)}; see ./dev test --list")
    else:
        builds = {n for p in all_parts.values() for n in p.needs}
        chosen = [n for n, p in all_parts.items() if n not in builds and (o.again or not passed(p, key[n], kind) or (kind == "own" and n in CORE))]
    # A build is used again whenever the files it is made of are the same: it is the same program.
    needed = {n for c in chosen for n in all_parts[c].needs}
    builds = [n for n in needed if n not in chosen and not passed(all_parts[n], key[n], "own")]
    chosen = [all_parts[n] for n in dict.fromkeys([*builds, *chosen])]
    skipped = len(all_parts) - len(chosen)
    print(f"check: {len(chosen)} to run, {skipped} " + ("passed before on exactly this" if kind == "all" else "that these changes do not touch, or that passed since"), flush=True)
    bad, times = run(chosen, key, lambda text: print(text, flush=True))
    if sources() != files:
        for p in chosen:
            (PASSED / f"{p.name}.json").unlink(missing_ok=True)
        print("check: files changed meanwhile, so none of this counts")
        bad = bad or ["unchanged files"]
    print(f"check: {'FAILED: ' + ', '.join(bad) if bad else 'PASSED'}, {time.monotonic() - begun:.0f} s")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
