#!/bin/bash
# repo.sh SITE NEW.rpm [OLD.rpm...]: signs NEW.rpm in place, then writes the dnf repository SITE/rpm with every package.
# Needs RPM_GPG_PRIVATE_KEY and RPM_GPG_KEY_ID (the full fingerprint). Old packages must carry the same signature.
set -euo pipefail
fail() { echo "repo: $*" >&2; exit 1; }
[ -n "${RPM_GPG_PRIVATE_KEY:-}" ] && [ -n "${RPM_GPG_KEY_ID:-}" ] || fail "RPM_GPG_PRIVATE_KEY and RPM_GPG_KEY_ID are not set. Nothing is published unsigned."
[[ $RPM_GPG_KEY_ID =~ ^[0-9A-Fa-f]{40}$ ]] || fail "RPM_GPG_KEY_ID must be the full fingerprint, 40 characters without spaces"
site=$1 new=$2; shift
url=${PIDUF_REPO_URL:-https://celso-alexandre.github.io/piduf}
work=$(mktemp -d); trap 'gpgconf --kill all 2>/dev/null; rm -rf "$work"' EXIT
export GNUPGHOME=$work/gpg; mkdir -m 700 "$GNUPGHOME"
gpg --batch --quiet --import <<< "$RPM_GPG_PRIVATE_KEY"; unset RPM_GPG_PRIVATE_KEY
rm -rf "$site/rpm"; mkdir -p "$site/rpm/packages"
key=$site/rpm/RPM-GPG-KEY-piduf
gpg --batch --armor --export "$RPM_GPG_KEY_ID" > "$key"; [ -s "$key" ] || fail "the private key is not the one of RPM_GPG_KEY_ID"

rpmsign --define "_gpg_name $RPM_GPG_KEY_ID" --addsign "$new"
# A database with this key only: any other signature, or none, is refused.
rpmkeys --dbpath "$work/db" --import "$key"
for p in "$@"; do
  rpmkeys --dbpath "$work/db" --define '_pkgverify_level all' --checksig "$p" || fail "$p is not signed with this key"
  cp "$p" "$site/rpm/packages/"
done
createrepo_c --quiet "$site/rpm"
gpg --batch --yes --local-user "$RPM_GPG_KEY_ID" --armor --detach-sign "$site/rpm/repodata/repomd.xml"
gpg --batch --verify "$site/rpm/repodata/repomd.xml.asc" "$site/rpm/repodata/repomd.xml"
cat > "$site/rpm/piduf.repo" <<R
[piduf]
name=Piduf
baseurl=$url/rpm/
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=$url/rpm/RPM-GPG-KEY-piduf
R
