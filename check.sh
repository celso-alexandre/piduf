#!/bin/sh
# Builds, runs the tests and saves a picture of each screen to $1. Fails if a test fails or QML complains.
set -e
cd "$(dirname "$0")"
out=${1:-target/shots}; mkdir -p "$out"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
TMPDIR=$(mktemp -d); export TMPDIR
trap 'rm -rf "$TMPDIR"' EXIT
bad=0
cargo test --offline --locked > "$out/cargo.log" 2>&1 || bad=1
grep -E '^(error|test |warning: unused)|-->|panicked|^  Error' "$out/cargo.log" || true
cargo test --offline --locked corpus_slow -- --ignored --nocapture > "$out/corpus.log" 2>&1 || { bad=1; grep -E '^(error|test )|panicked|^[a-z0-9.-]+ \[' "$out/corpus.log"; }
grep '^test .*corpus_slow' "$out/corpus.log" || true
for kind in "" --release; do
  cargo build --offline --locked $kind > "$out/cargo.log" 2>&1 || { grep -E '^error|-->' "$out/cargo.log"; exit 1; }
done
rm "$out/cargo.log"

# A private Qt symbol ties the program to one Qt version: it would not start on the next.
if nm -D --undefined-only target/release/piduf | grep PRIVATE_API; then
  echo "test release::no_private_qt ... FAILED"; bad=1
else
  echo "test release::no_private_qt ... ok"
fi

# The window itself, frame by frame, with the drawing slowed down. Then the pictures.
python3 -I tests/ui/make.py "$out"
xargs -P 4 -L 1 python3 -I tests/ui/run.py "$out" target/debug/piduf <<T || bad=1
test print 1 many
test pixels 1 pattern
test pixels 1.25 pattern
test doubt 1 doubt
test turn 1 turn
test calm 1 turn
test theme 1 pattern
test bars 1 pattern
test bars 1.25 pattern
test pages 1 pages
test back 1 pages
test none 1 pattern
test zoom 1 pattern
test trial 1 pattern
test icons 1 pattern
test keys 1 sample
test icons 1.25 pattern
test qr 1 pattern
test qr 1.25 pattern
test flash 1 pattern
test stuck 1 pattern
shot read 1 sample
shot print 1 sample
shot print-range 1 sample
shot print-more 1 sample
shot print-stop 1 sample
shot print-fit 1 sample
shot queue 1 sample
shot find 1 sample
shot zoom 1 sample
shot none 1 sample
shot read-dark 1 sample
shot print-dark 1 sample
shot print-doubt 1 doubt
shot narrow 1 sample
shot print-narrow 1 sample
shot print-turn 1 sample
shot print-check 1 sample
shot print-differs 1 sample
shot test-start 1 sample
shot test-stopped 1 sample
shot test-place 1 sample
shot test-again 1 sample
shot test-scan 1 sample
shot test-choose 1 sample
shot test-ask 1 sample
shot test-ok 1 sample
shot test-position 1 sample
shot test-wrong 1 sample
shot test-lost 1 sample
shot test-none 1 sample
shot test-start-dark 1 sample
shot test-place-dark 1 sample
shot test-wrong-dark 1 sample
shot test-lost-dark 1 sample
shot test-place-narrow 1 sample
shot test-wrong-narrow 1 sample
shot test-lost-narrow 1 sample
shot test-line-never 1 sample
shot test-line-verified 1 sample
shot test-line-position 1 sample
shot test-line-changed 1 sample
shot test-line-wrong 1 sample
shot test-line-position-dark 1 sample
shot test-line-position-narrow 1 sample
T
[ $bad = 0 ] || echo "Some tests failed."
exit $bad
