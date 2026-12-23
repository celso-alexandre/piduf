#!/bin/sh
# Builds, runs the tests and saves a picture of each screen to $1.
set -e
cd "$(dirname "$0")"
out=${1:-target/shots}; mkdir -p "$out"
cargo test --offline 2>&1 | grep -E '^(error|test |warning: unused)|-->|panicked|qml:|^  Error' 
cargo build --offline 2>&1 | grep -E '^error|qml:' || true
for v in read print print-range print-more print-stop print-fit queue find; do
  QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software PIDUF_SHOT="$out/$v.png" PIDUF_VIEW=$v timeout 25 target/debug/piduf "$out/sample.pdf" > "$out/$v.log" 2>&1 &
done
wait
grep -hvE 'propagateSizeHints|^$' "$out"/*.log | sort | uniq -c | head -40
