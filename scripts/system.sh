#!/usr/bin/env bash
# system.sh <max days>: the Fedora libraries Piduf links or runs, against Fedora's security updates.
# A pending update is a warning, because it is fixed with dnf and not by a new Piduf. Not knowing is a failure.
set -uo pipefail
days=${1:-7}
packages=(poppler-glib poppler qpdf-libs cairo qt6-qtbase qt6-qtdeclarative qt6-qtwayland qt6-qtsvg cups cups-libs cups-ipptool cups-filters glib2 mesa-dri-drivers fontconfig freetype libjpeg-turbo openjpeg libtiff libpng lcms2 nss gnutls bubblewrap glibc python3)
fail() { echo "system: NOT CHECKED: $*" >&2; exit 1; }
command -v rpm >/dev/null && command -v dnf >/dev/null && command -v jq >/dev/null || fail "rpm, dnf or jq is missing"
installed=()
for p in "${packages[@]}"; do
  v=$(LC_ALL=C rpm -q --qf '%{NAME} %{VERSION}-%{RELEASE}\n' "$p" 2>/dev/null | sort -u | head -1) && { installed+=("$p"); echo "system: $v"; } || echo "system: $p is not installed"
done
# The system's copy or this user's (dnf makecache, without sudo), whichever is newer. The date is when Fedora
# made the data: dnf stamps its own copies with the time of copying, which says nothing.
newest=0 cache=
for c in /var/cache/libdnf5 "$HOME/.cache/libdnf5"; do
  t=$(dnf -C --setopt=cachedir="$c" repo info updates --json 2>/dev/null | jq -r '.[0].revision // 0' 2>/dev/null)
  [[ $t =~ ^[0-9]{10}$ ]] || t=0
  [ "$t" -gt "$newest" ] && { newest=$t; cache=$c; }
done
[ "$newest" -gt 0 ] || fail "no Fedora update data on this computer (dnf makecache)"
age=$(( ($(date +%s) - newest) / 86400 ))
[ "$age" -le "$days" ] || fail "Fedora's update data is $age days old, maximum $days (dnf makecache)"
list=$(dnf -C --setopt=cachedir="$cache" advisory list --updates --security --json 2>/dev/null) && echo "$list" | jq -e 'type == "array"' >/dev/null || fail "dnf gave no answer"
pending=0
while IFS=$'\t' read -r id severity nevra; do
  for p in "${installed[@]}"; do
    [[ $nevra =~ ^$p-[0-9] ]] && { echo "system: WARNING: security update waiting: $nevra ($id, $severity)"; pending=1; }
  done
done < <(echo "$list" | jq -r '.[] | [.name, .severity, .nevra] | @tsv')
[ $pending = 0 ] && echo "system: ok, no security update waiting (data is $age days old)" || echo "system: update with: sudo dnf upgrade --security"
exit 0
