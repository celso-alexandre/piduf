#!/bin/bash
# screens.sh test|shot NAME:SCALE:PDF...: runs these screen tests, or takes these pictures, two at a time.
kind=$1; shift
out=/tmp/screens; mkdir -p $out target/shots
python3 -I tests/ui/make.py $out || exit 1
printf '%s\n' "$@" | tr : ' ' | xargs -P 2 -L 1 python3 -I tests/ui/run.py $out target/release/piduf "$kind"; code=$?
cp $out/*.log target/shots/; cp $out/*.png target/shots/ 2>/dev/null
exit $code
