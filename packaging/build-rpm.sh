#!/bin/bash
# build-rpm.sh: the RPM in target/rpm. Runs through scripts/inside.sh, which has put the crates, each checked against
# Cargo.lock, in /tmp/vendor. On this computer: ./dev rpm
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
top=$PWD/target/rpmbuild
rm -rf "$top" target/rpm; mkdir -p "$top"/{SOURCES,BUILD,RPMS,tmp} target/rpm
tar --exclude=./target --exclude=./.dev --exclude=./.git --exclude=./.qmlls.ini --transform="s,^\.,piduf-$version," -czf "$top/SOURCES/piduf-$version.tar.gz" .
tar -C /tmp -czf "$top/SOURCES/piduf-$version-vendor.tar.gz" vendor
rpmbuild -bb "$@" --define "_topdir $top" --define "_tmppath $top/tmp" --define "pkg_version $version" --define "_buildhost piduf" packaging/piduf.spec
cp "$top"/RPMS/x86_64/*.rpm target/rpm/
rm -rf "$top"
ls -l target/rpm
