"""Proves the scan blocks what it must. Everything is made up here: pretend crates, copies of the index with other dates."""
import json, os, pathlib, shutil, subprocess, sys, tempfile, time

root = pathlib.Path(__file__).resolve().parents[2]
bad = []


def check(name, ok, detail=""):
    print(("ok      " if ok else "FAILED  ") + name + (f"\n{detail[-1500:]}" if not ok else ""))
    if not ok:
        bad.append(name)


if sys.argv[1:] == ["inside"]:
    work = pathlib.Path("/tmp/gate")
    good = work / "good"
    (good / "src").mkdir(parents=True)
    (good / "src/main.rs").write_text("fn main() {}")
    for f in ("Cargo.toml", "Cargo.lock", "build.rs"):
        shutil.copyfile(root / f, good / f)
    # A copy of the index that looks downloaded now; the real one may be old.
    fresh = work / "index"
    shutil.copytree("/index", fresh, copy_function=shutil.copyfile)

    def scan(folder, *more, env={}):
        done = subprocess.run([sys.executable, "-I", str(root / "scripts/scan.py"), "--dir", str(folder), "--index", str(fresh), *more], capture_output=True, text=True, env=os.environ | env)
        return done.returncode, done.stdout + done.stderr

    def pretend(name, version, crate, crate_version, extra=""):
        """A project with one pretend crate, as if it came from crates.io."""
        folder, vendor, home = work / name, work / f"{name}-vendor", work / f"{name}-home"
        for d in (folder / "src", vendor / f"{crate}-{crate_version}/src", home):
            d.mkdir(parents=True)
        (folder / "src/main.rs").write_text("fn main() {}")
        (folder / "Cargo.toml").write_text(f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\npublish = false\n[dependencies]\n{crate} = "{version}"\n')
        source = "registry+https://github.com/rust-lang/crates.io-index"
        (folder / "Cargo.lock").write_text(f'version = 4\n\n[[package]]\nname = "{name}"\nversion = "0.1.0"\ndependencies = [\n "{crate}",\n]\n\n[[package]]\nname = "{crate}"\nversion = "{crate_version}"\nsource = "{source}"\nchecksum = "{"0" * 64}"\n')
        (vendor / f"{crate}-{crate_version}/src/lib.rs").write_text("")
        (vendor / f"{crate}-{crate_version}/Cargo.toml").write_text(f'[package]\nname = "{crate}"\nversion = "{crate_version}"\nedition = "2021"\nlicense = "MIT"\n{extra}')
        if "build" in extra:
            (vendor / f"{crate}-{crate_version}/build.rs").write_text("fn main() {}")
        (vendor / f"{crate}-{crate_version}/.cargo-checksum.json").write_text(json.dumps({"files": {}, "package": "0" * 64}))
        (home / "config.toml").write_text(f'[source.crates-io]\nreplace-with = "v"\n[source.v]\ndirectory = "{vendor}"\n')
        if not (fresh / "x").exists():
            (fresh / "x").mkdir()
        return folder, {"CARGO_HOME": str(home)}

    code, text = scan(good)
    check("the real lock file passes with a fresh index", code == 0, text)

    folder, env = pretend("vulnerable", "=1.6.0", "smallvec", "1.6.0")
    code, text = scan(folder, env=env)
    check("a crate with a known vulnerability is refused", code != 0 and "RUSTSEC-2021-0003" in text, text)
    folder, env = pretend("loose", "1.6.0", "smallvec", "1.6.0")
    code, text = scan(folder, env=env)
    check("a version without = is refused", code != 0 and "not pinned" in text, text)
    folder, env = pretend("unread", "=9.9.9", "made-up", "9.9.9", 'build = "build.rs"\n')
    code, text = scan(folder, env=env)
    check("a build script nobody read is refused", code != 0 and "not read yet: made-up 9.9.9 custom-build" in text, text)
    check("a crate missing from the index counts as not checked", "NOT CHECKED, no index entry" in text, text)
    folder, env = pretend("copyleft", "=9.9.8", "made-up", "9.9.8")
    toml = work / "copyleft-vendor/made-up-9.9.8/Cargo.toml"
    toml.write_text(toml.read_text().replace("MIT", "AGPL-3.0-only"))
    code, text = scan(folder, env=env)
    check("a licence outside the list is refused", code != 0 and "licenses FAILED" in text, text)

    day = 86400
    code, text = scan(good, "--now", str(time.time() + 40 * day))
    check("an old advisory database is refused", code != 0 and "RustSec database is" in text, text)
    code, text = scan(good, "--advisories", "/tmp/nowhere")
    check("a missing advisory database is refused", code != 0 and "no RustSec database" in text, text)
    old = work / "old"
    shutil.copytree(fresh, old, copy_function=shutil.copyfile)
    for f in old.rglob("serde"):
        os.utime(f, (time.time() - 8 * day,) * 2)
    code, text = scan(good, "--index", str(old))
    check("an old crate index is refused", code != 0 and "crate index is 8 days old" in text, text)
    code, text = scan(good, "--index", "/tmp/nowhere")
    check("a missing crate index is refused", code != 0 and "no index entry" in text, text)
    code, text = scan(good, "--deny", "cargo-deny-missing")
    check("a missing cargo-deny is refused", code != 0 and "is not installed" in text, text)
    code, text = scan(good, "--min-age", "36500")
    check("a crate published too recently is refused", code != 0 and "minimum 36500" in text, text)
    yanked = work / "yanked"
    shutil.copytree(fresh, yanked, copy_function=shutil.copyfile)
    entry = next(yanked.rglob("cxx-qt"))
    entry.write_bytes(entry.read_bytes().replace(b'"yanked":false', b'"yanked":true'))
    code, text = scan(good, "--index", str(yanked))
    check("a yanked crate is refused", code != 0 and "YANKED" in text, text)

    lock = work / "Cargo.lock"
    first = next(l for l in (root / "Cargo.lock").read_text().splitlines() if l.startswith("checksum"))
    lock.write_text((root / "Cargo.lock").read_text().replace(first, f'checksum = "{"0" * 64}"'))
    done = subprocess.run([sys.executable, "-I", str(root / "scripts/crates.py"), str(lock), "/tmp/gate/out", *map(str, pathlib.Path("/crates").iterdir())], capture_output=True, text=True)
    check("a crate that differs from Cargo.lock is not unpacked", done.returncode != 0 and "CHECKSUM DOES NOT MATCH" in done.stderr, done.stderr)
    sys.exit(1 if bad else 0)

# Outside the container: the same failures must stop ./dev release and install.sh.
with tempfile.TemporaryDirectory(prefix="gate-", dir=os.environ.get("TMPDIR", "/tmp")) as folder:
    copy = pathlib.Path(folder) / "piduf"
    shutil.copytree(root, copy, ignore=shutil.ignore_patterns("target", ".dev", ".git", "__pycache__"))

    def dev(*arguments, **env):
        done = subprocess.run([str(copy / "dev"), *arguments], capture_output=True, text=True, env=os.environ | env)
        return done.returncode, done.stdout + done.stderr

    def blocked(name, sign, **env):
        code, text = dev("release", **env)
        check(name, code != 0 and sign in text and not (copy / ".dev/release").exists() and not (copy / "target/release").exists(), text)

    planted = copy / "note.txt"
    planted.write_text("AKIA" + "ABCDEFGHIJKLMNOP")
    blocked("a secret in the source blocks a release", "note.txt:1: AWS key")
    planted.unlink()
    toml = copy / "scripts/reviewed.txt"
    kept = toml.read_text()
    toml.write_text("")
    blocked("unread build scripts block a release", "not read yet")
    toml.write_text(kept)
    stub = pathlib.Path(folder) / "bin"
    stub.mkdir()
    for name, body in (("no", "exit 1"), ("old", f"""echo '[{{"revision":"{int(time.time()) - 8 * 86400}"}}]'""")):
        (stub / "dnf").write_text("#!/bin/sh\n" + body + "\n")
        (stub / "dnf").chmod(0o755)
        blocked(f"{name} Fedora update data blocks a release", "system: NOT CHECKED", PATH=f"{stub}:{os.environ['PATH']}")
    scan = copy / "scripts/scan.py"
    scan.write_text(scan.read_text().replace('default="cargo-deny"', 'default="cargo-deny-missing"'))
    blocked("a missing cargo-deny blocks a release", "is not installed")

    # install.sh, with a pretend release in a pretend home
    release, home = pathlib.Path(folder) / "release", pathlib.Path(folder) / "home"

    def install(age_days=0, spoil=None):
        shutil.rmtree(release, ignore_errors=True)
        release.mkdir()
        home.mkdir(exist_ok=True)
        (release / "piduf.bin").write_text("pretend")
        for f in ("launcher/piduf", "icons/piduf.svg", "install.sh"):
            shutil.copy(root / f, release)
        (release / "scanned").write_text(str(int(time.time() - age_days * 86400)))
        sums = subprocess.run(["sha256sum", "piduf.bin", "piduf", "piduf.svg", "install.sh", "scanned"], cwd=release, capture_output=True, text=True).stdout
        (release / "SHA256SUMS").write_text(sums)
        if spoil:
            spoil()
        done = subprocess.run(["sh", str(release / "install.sh")], capture_output=True, text=True, env={"HOME": str(home), "PATH": "/usr/bin"})
        return done.returncode, done.stdout + done.stderr

    for name, code_text in (
        ("install refuses a release scanned 8 days ago", install(8)),
        ("install refuses a changed program", install(0, lambda: (release / "piduf.bin").write_text("other"))),
        ("install refuses a release without a scan date", install(0, lambda: (release / "scanned").unlink())),
    ):
        check(name, code_text[0] != 0 and not (home / ".local/bin/piduf").exists(), code_text[1])
    code, text = install()
    check("install accepts a fresh release", code == 0 and (home / ".local/bin/piduf").exists() and (home / ".local/lib/piduf/piduf").read_text() == "pretend", text)

print(f"gate: {'FAILED: ' + ', '.join(bad) if bad else 'PASSED'}")
sys.exit(1 if bad else 0)
