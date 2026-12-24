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
# 0.1.0 installed where Qt was older than the one it was built with, and did not start.
qt=$(rpm -q --qf '%{version}' qt6-qtbase-devel | grep -oE '^6[.][0-9]+')
for part in qtbase qtdeclarative; do
  rpm -qp --requires target/rpm/*.rpm | grep -qxF "qt6-$part(x86-64) >= $qt" || { echo "build-rpm: the package does not ask for qt6-$part $qt"; exit 1; }
done
ls -l target/rpm
