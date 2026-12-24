#!/bin/bash
# Builds the unit tests as target/unit, in a folder of their own, so that they can be built next to the program.
set -euo pipefail
export CARGO_TARGET_DIR=/src/target/test
made=$(cargo test --no-run --locked --offline --quiet --message-format=json | python3 -Ic 'import json, sys
print(*[m["executable"] for m in map(json.loads, sys.stdin) if m.get("profile", {}).get("test") and m.get("executable")])')
[ -f "$made" ] || { echo "unit: no test program"; exit 1; }
rm -f target/unit; cp "$made" target/unit
