#!/bin/bash
# try-repo.sh: ONLY in a throwaway container, as its root, after build-rpm.sh. Signs target/rpm with a key that lives for
# this run, and gives the repository to try.sh. Also checks that a changed package and changed metadata are refused.
set -euo pipefail
[ -e /run/.containerenv ] || [ -e /.dockerenv ] || { echo "try-repo: only in a container" >&2; exit 1; }
cd "$(dirname "$(realpath "$0")")/.."
work=$(mktemp -d); export GNUPGHOME=$work/gpg; mkdir -m 700 "$GNUPGHOME"
gpg --batch --quiet --passphrase '' --quick-gen-key "Piduf throwaway test key" rsa4096 sign 1d
id=$(gpg --batch --with-colons --list-keys | awk -F: '$1 == "fpr" { print $10; exit }')
key=$(gpg --batch --armor --export-secret-keys "$id")
cp target/rpm/*.rpm "$work"/
if RPM_GPG_PRIVATE_KEY= RPM_GPG_KEY_ID= bash packaging/repo.sh "$work/site" "$work"/*.rpm 2>/dev/null; then echo "try-repo: published without a key"; exit 1; fi
RPM_GPG_PRIVATE_KEY=$key RPM_GPG_KEY_ID=$id bash packaging/repo.sh "$work/site" "$work"/*.rpm

mkdir -p /etc/yum.repos.d
refused() { # what, file to change
  rm -rf "$work/bad"; cp -r "$work/site" "$work/bad"
  printf x >> "$work"/bad/rpm/$2
  sed "s,https://.*/piduf/,file://$work/bad/," "$work/site/rpm/piduf.repo" > /etc/yum.repos.d/piduf-try.repo
  if dnf install -y --repo=piduf --setopt=cachedir="$work/cache-$1" ${PIDUF_DNF:-} piduf > "$work/log" 2>&1 || rpm -q piduf >/dev/null; then echo "try-repo: $1 was accepted"; cat "$work/log"; exit 1; fi
  why=$(grep -iE 'bad signature|verif|checksum|size mismatch|invalid|fail' "$work/log" | head -1) || { echo "try-repo: $1 failed for another reason"; cat "$work/log"; exit 1; }
  echo "ok      changed $1 refused: $why"
}
refused metadata repodata/repomd.xml
refused package 'packages/*.rpm'
bash packaging/try.sh "$work/site" target/probe
rm -rf "$work"
