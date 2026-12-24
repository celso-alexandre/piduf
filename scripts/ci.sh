#!/bin/bash
# Runs in GitHub's container, through scripts/inside.sh and without network: the tests that work there.
set -euo pipefail
ip link set lo up 2>/dev/null || true # a new network namespace starts with it down
python3 -I tests/launcher.py
bash scripts/unit.sh
target/unit
cargo build --release --locked --offline
rustc --edition 2024 -O -o target/probe tests/sandbox/probe.rs
sh scripts/private.sh target/release/piduf
python3 -Ic 'import sys; sys.path.insert(0, "scripts"); import check; print(*(f"{name}:{scale}:{pdf}" for name, pdf, scale in check.OUTSIDE), sep="\n")' |
  xargs bash scripts/screens.sh test
