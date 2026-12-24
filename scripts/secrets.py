"""Looks for secrets and personal data in what git would commit. Never prints what it found, only where."""
import getpass, os, pathlib, re, socket, subprocess, sys

root = pathlib.Path(__file__).resolve().parent.parent
if len(sys.argv) > 1:
    root = pathlib.Path(sys.argv[1]).resolve()
if (root / ".git").exists():
    done = subprocess.run(["git", "-C", str(root), "ls-files", "-z", "-co", "--exclude-standard"], capture_output=True)
    if done.returncode:
        sys.exit("secrets: NOT CHECKED: git failed")
    names = [os.fsdecode(n) for n in done.stdout.split(b"\0") if n]
else:
    ignored = {l.strip("/") for l in (root / ".gitignore").read_text().split()} if (root / ".gitignore").exists() else set()
    names = [str(p.relative_to(root)) for p in root.rglob("*") if p.is_file() and not ignored & set(p.relative_to(root).parts)]
if not names:
    sys.exit("secrets: NOT CHECKED: no files")

me, host = getpass.getuser(), socket.gethostname().split(".")[0]
RULES = {
    "private key": r"-----BEGIN [A-Z ]*PRIVATE KEY",
    "AWS key": r"\b(AKIA|ASIA)[A-Z0-9]{16}\b",
    "GitHub token": r"\bgh[pousr]_[A-Za-z0-9]{30,}|\bgithub_pat_[A-Za-z0-9_]{30,}",
    "API key": r"\bsk-[A-Za-z0-9_-]{20,}|\bAIza[A-Za-z0-9_-]{35}|\bxox[abpr]-[A-Za-z0-9-]{10,}",
    "JWT": r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}",
    "password in an address": r"[a-z][a-z0-9+.-]*://[^\s/:@\"'{}]+:[^\s/@\"'{}]+@",
    "password": r"(?i)\b(password|passwd|senha|secret|api_?key|token)\b[\"']?\s*[:=]\s*[\"'][^\"'\s{}$<>]{8,}[\"']",
    "home folder": r"/home/(?!piduf\b|USER\b|\$|\{|<|\")[a-z_][\w-]*",
    "this user's name": rf"(?i)\b{re.escape(me)}\b" if len(me) > 3 and me not in ("root", "runner") else None,
    "this computer's name": rf"(?i)\b{re.escape(host)}\b" if len(host) > 3 and host not in ("localhost", "fedora", "linux") else None,
    "e-mail": r"\b[\w.+-]+@(?!example\.)[\w-]+\.[a-z]{2,}\b",
    "private address": r"\b(192\.168|10\.\d{1,3}|172\.(1[6-9]|2\d|3[01]))\.\d{1,3}\.\d{1,3}\b",
    "MAC address": r"\b([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}\b",
    "CPF": r"\b\d{3}\.\d{3}\.\d{3}-\d{2}\b",
}
RULES = {k: re.compile(v) for k, v in RULES.items() if v}
FILES = re.compile(r"(^|/)(\.env(\..*)?|id_(rsa|ed25519|ecdsa)|.*\.(pem|p12|pfx|key|jks|kdbx)|credentials(\.json|\.toml)?|\.netrc)$")
bad = 0
for name in sorted(names):
    path = root / name
    if FILES.search(name):
        print(f"secrets: {name}: a file that usually holds secrets"); bad += 1
    if path.is_symlink() or not path.is_file():
        continue
    text = path.read_bytes().decode(errors="replace")
    for number, line in enumerate(text.splitlines(), 1):
        for rule, pattern in RULES.items():
            if pattern.search(line):
                print(f"secrets: {name}:{number}: {rule}"); bad += 1
if bad:
    sys.exit(f"secrets: FAILED, {bad} found")
print(f"secrets: ok, {len(names)} files")
