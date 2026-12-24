#!/bin/bash
# Runs inside the container: unpacks the checked crates to memory, then runs the command.
set -euo pipefail
mkdir -p "$HOME" "$CARGO_HOME/registry" /tmp/vendor /tmp/run
chmod 700 /tmp/run
[ -d /index ] && ln -sfn /index "$CARGO_HOME/registry/index"
python3 -I /src/scripts/crates.py /src/Cargo.lock /tmp/vendor /crates/*
cat > "$CARGO_HOME/config.toml" <<C
[source.crates-io]
replace-with = "checked"
[source.checked]
directory = "/tmp/vendor"
[net]
offline = true
C
exec "$@"
