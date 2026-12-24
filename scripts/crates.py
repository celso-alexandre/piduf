"""crates.py <Cargo.lock> <out> <cache>...: unpacks each crate only if its SHA-256 is the one in Cargo.lock."""
import hashlib, io, json, os, pathlib, sys, tarfile, tomllib

lock, out, caches = sys.argv[1], pathlib.Path(sys.argv[2]), [pathlib.Path(p) for p in sys.argv[3:]]
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
bad = []
for p in tomllib.loads(pathlib.Path(lock).read_text())["package"]:
    if "source" not in p:
        continue
    name = f"{p['name']}-{p['version']}"
    if p["source"] != REGISTRY or "checksum" not in p:
        bad.append(f"{name}: not from crates.io, or without a checksum")
        continue
    found = [c / f"{name}.crate" for c in caches if (c / f"{name}.crate").is_file()]
    data = next((d for d in (f.read_bytes() for f in found) if hashlib.sha256(d).hexdigest() == p["checksum"]), None)
    if data is None:
        bad.append(f"{name}: " + ("CHECKSUM DOES NOT MATCH Cargo.lock" if found else "not on this computer (./dev update)"))
        continue
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
        tar.extractall(out, filter="data")
    (out / name / ".cargo-checksum.json").write_text(json.dumps({"files": {}, "package": p["checksum"]}))
    # The same dates every time, or cargo takes the crates for changed and builds all of them again.
    for path in [out / name, *(out / name).rglob("*")]:
        os.utime(path, (1_000_000_000,) * 2)
if bad:
    sys.exit("crates: " + "\ncrates: ".join(bad))
