"""Checks the crates in Cargo.lock. Runs in the container, without network. Anything it cannot check counts as a failure.

--review lists build scripts and proc macros that nobody has read yet; add --accept to print the lines for reviewed.txt.
"""
import argparse, json, os, pathlib, re, shutil, subprocess, sys, time, tomllib
from datetime import datetime

a = argparse.ArgumentParser()
a.add_argument("--dir", default="/src")
a.add_argument("--advisories", default="/advisories")
a.add_argument("--index", default="/index")
a.add_argument("--deny", default="cargo-deny")
a.add_argument("--now", type=float, default=time.time())
a.add_argument("--max-days", type=int, default=7)
a.add_argument("--min-age", type=int, default=14)
a.add_argument("--review", action="store_true")
a.add_argument("--accept", action="store_true")
o = a.parse_args()
DAY = 86400
folder = pathlib.Path(o.dir)
packages = tomllib.loads((folder / "Cargo.lock").read_text())["package"]
crates = [p for p in packages if "source" in p]
failures = []


def step(name, problems, good):
    for p in problems:
        print(f"scan: {name}: {p}")
    if problems:
        failures.append(name)
    else:
        print(f"scan: {name}: ok, {good}")


def pins():
    manifest = tomllib.loads((folder / "Cargo.toml").read_text())
    bad = []
    for table in ("dependencies", "build-dependencies", "dev-dependencies"):
        for name, spec in manifest.get(table, {}).items():
            version = spec if isinstance(spec, str) else spec.get("version", "")
            if not version.startswith("="):
                bad.append(f"{name} is not pinned with =")
    return bad


def index():
    """The index says what was yanked and when each version came out."""
    bad, oldest = [], o.now
    for p in crates:
        name = p["name"]
        place = {1: "1", 2: "2", 3: f"3/{name[0]}"}.get(len(name), f"{name[:2]}/{name[2:4]}")
        found = next(iter(pathlib.Path(o.index).glob(f"index.crates.io-*/.cache/{place}/{name}")), None)
        lines = re.split(rb"[\0\n]", found.read_bytes()) if found else []
        entry = next((e for e in (json.loads(l) for l in lines if l.startswith(b"{")) if e["vers"] == p["version"]), None)
        label = f"{name} {p['version']}"
        if entry is None:
            bad.append(f"{label}: NOT CHECKED, no index entry (./dev update)")
            continue
        oldest = min(oldest, found.stat().st_mtime)
        if entry["yanked"]:
            bad.append(f"{label}: YANKED by its author")
        if entry["cksum"] != p["checksum"]:
            bad.append(f"{label}: checksum differs from crates.io")
        if not entry.get("pubtime"):
            bad.append(f"{label}: NOT CHECKED, no publication date")
        elif (age := (o.now - datetime.fromisoformat(entry["pubtime"]).timestamp()) / DAY) < o.min_age:
            bad.append(f"{label}: published {age:.0f} days ago, minimum {o.min_age}")
    days = (o.now - oldest) / DAY
    if days > o.max_days:
        bad.append(f"NOT CHECKED: the crate index is {days:.0f} days old, maximum {o.max_days} (./dev update)")
    return bad


def advisory_age():
    repos = list(pathlib.Path(o.advisories).glob("advisory-db-*"))
    if len(repos) != 1:
        return ["NOT CHECKED: no RustSec database (./dev update)"]
    done = subprocess.run(["git", "-C", str(repos[0]), "log", "-1", "--format=%ct"], capture_output=True, text=True)
    if done.returncode:
        return ["NOT CHECKED: the RustSec database cannot be read"]
    age = (o.now - int(done.stdout)) / DAY
    fetched = repos[0] / ".git/FETCH_HEAD"
    checked = (o.now - fetched.stat().st_mtime) / DAY if fetched.exists() else age
    if age < -1:
        return ["NOT CHECKED: the RustSec database is from the future"]
    # A quiet week at RustSec is fine if we looked recently; a month is not.
    if age > o.max_days and (checked > o.max_days or age > 30):
        return [f"NOT CHECKED: the RustSec database is {age:.0f} days old, maximum {o.max_days} (./dev update)"]
    return []


def deny():
    tool = shutil.which(o.deny)
    if not tool:
        return [f"NOT CHECKED: {o.deny} is not installed (sudo dnf install cargo-deny)"]
    copy = pathlib.Path("/tmp/advisories")
    shutil.rmtree(copy, ignore_errors=True)
    if pathlib.Path(o.advisories).is_dir():
        shutil.copytree(o.advisories, copy, symlinks=True, ignore=shutil.ignore_patterns("db.lock"))
    done = subprocess.run([tool, "--offline", "--locked", "--manifest-path", str(folder / "Cargo.toml"), "--config", "/src/deny.toml", "--color", "never", "check", "--hide-inclusion-graph"], capture_output=True, text=True)
    text = done.stdout + done.stderr
    if done.returncode == 0 and "advisories ok, bans ok, licenses ok, sources ok" in text:
        return []
    shown = re.findall(r"^(?:error.*|.*ID: RUSTSEC.*|.*\[ERROR\].*|advisories .*)$", text, re.M)
    return [re.sub(r"^[\s│├=]+", "", s) for s in shown] or ["NOT CHECKED: cargo-deny gave no clear answer: " + text[-600:]]


def unread():
    """Crates that run code during the build: a build script or a proc macro."""
    done = subprocess.run(["cargo", "metadata", "--offline", "--locked", "--format-version", "1", "--manifest-path", str(folder / "Cargo.toml")], capture_output=True, text=True)
    if done.returncode:
        return None, done.stderr[-600:]
    sums = {(p["name"], p["version"]): p["checksum"] for p in crates}
    read = {tuple(l.split()[:4]) for l in pathlib.Path("/src/scripts/reviewed.txt").read_text().splitlines() if l and not l.startswith("#")}
    out = []
    for p in json.loads(done.stdout)["packages"]:
        kinds = {k for t in p["targets"] for k in t["kind"]} & {"custom-build", "proc-macro"}
        if p["source"] and kinds:
            line = (p["name"], p["version"], "+".join(sorted(kinds)), sums[p["name"], p["version"]])
            if line not in read:
                paths = [t["src_path"] for t in p["targets"] if set(t["kind"]) & kinds]
                out.append((" ".join(line), paths))
    return out, ""


new, trouble = unread()
if o.review:
    if new is None:
        sys.exit("review: " + trouble)
    for line, paths in new:
        print(line)
        if o.accept:
            print("ACCEPT " + line)
        else:
            for p in paths:
                print(f"\n----- {p}\n{pathlib.Path(p).read_text()}")
    print(f"review: {len(new)} to read")
    sys.exit()

step("exact versions", pins(), "every direct crate is pinned")
step("index", index(), f"{len(crates)} crates, none yanked, all at least {o.min_age} days old")
step("advisory date", advisory_age(), f"at most {o.max_days} days old")
step("cargo-deny", deny(), "advisories, unmaintained, licences and sources")
step("build code", [f"NOT CHECKED: {trouble}"] if new is None else [f"not read yet: {l.rsplit(' ', 1)[0]} (./dev review)" for l, _ in new], "every build script and proc macro was read")
sys.exit("scan: crates FAILED: " + ", ".join(failures) if failures else 0)
