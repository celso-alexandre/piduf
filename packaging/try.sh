#!/bin/bash
# try.sh SITE PROBE: ONLY in a throwaway container, as its root. Installs Piduf from the repository in SITE with dnf, checking
# both signatures, starts it off screen, and runs the sandbox probe (tests/sandbox/probe.rs) in place of the program.
set -euo pipefail
[ -e /run/.containerenv ] || [ -e /.dockerenv ] || { echo "try: only in a container" >&2; exit 1; }
site=$(realpath "$1") probe=$(realpath "$2")
cd "$(dirname "$(realpath "$0")")/.."
mkdir -p /etc/yum.repos.d
sed "s,https://.*/piduf/,file://$site/," "$site/rpm/piduf.repo" > /etc/yum.repos.d/piduf-try.repo
dnf install -y --repo=piduf --setopt=install_weak_deps=False piduf ${PIDUF_DNF:-}
rpm -V piduf; rpm -qi piduf | grep -i signature
export PIDUF_LAUNCHER=/usr/bin/piduf
for part in window queues; do python3 -I tests/sandbox/run.py /usr/libexec/piduf/piduf "$probe" $part; done
install -m 755 "$probe" /usr/libexec/piduf/piduf
python3 -I tests/sandbox/run.py /usr/libexec/piduf/piduf "$probe" probe
dnf remove -y --no-autoremove piduf
[ ! -e /usr/bin/piduf ] && [ ! -e /usr/libexec/piduf ]
echo "try: PASSED"
