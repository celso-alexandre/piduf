#!/bin/bash
# Runs in the container (./dev limits): shows what crate code can reach there, and fails if it is too much.
bad=0
check() { if [ "$2" = "$3" ]; then echo "limits: ok      $1"; else echo "limits: FAILED  $1: $2"; bad=1; fi; }
writable() { [ -w "$1" ] && echo yes || echo no; }
check "source is read-only" "$(writable /src/src)" no
check "target can be written" "$(writable /src/target)" yes
check "crates are read-only" "$(writable /crates)" no
check "the compiler is read-only" "$(writable /rust/bin)" no
check "git history is hidden" "$(find /src/.git /src/.dev -mindepth 1 2>/dev/null | wc -l)" 0
check "no home folders" "$(ls -A /home /root 2>/dev/null | wc -l)" 0
check "no programs from /usr/local" "$(ls -A /usr/local | wc -l)" 0
check "no network card" "$(ls /sys/class/net)" lo
check "no session sockets" "$(find /run -type s 2>/dev/null | wc -l)" 0
check "no agents or displays" "$(env | grep -cE '^(SSH_|DBUS_|DISPLAY|WAYLAND_|GH_|AWS_|GITHUB_)')" 0
check "no capabilities" "$(awk '/^CapEff/ {print $2}' /proc/self/status)" 0000000000000000
check "no new privileges" "$(awk '/^NoNewPrivs/ {print $2}' /proc/self/status)" 1
check "system calls are filtered" "$(awk '/^Seccomp:/ {print $2}' /proc/self/status)" 2
check "processor is limited" "$(awk '{print ($1 != "max")}' /sys/fs/cgroup/cpu.max)" 1
check "memory is limited" "$(grep -c '^[0-9]' /sys/fs/cgroup/memory.max)" 1
exit $bad
