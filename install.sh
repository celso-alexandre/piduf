#!/bin/sh
# Installs for the current user: program, menu entry, icon. With --default, also becomes the PDF reader.
set -e
here=$(cd "$(dirname "$0")" && pwd)
bin="$HOME/.local/bin"; share="${XDG_DATA_HOME:-$HOME/.local/share}"
from="$here/piduf"; [ -f "$from" ] || from="$here/target/release/piduf"
mkdir -p "$bin" "$share/applications" "$share/icons/hicolor/scalable/apps"
install -m 755 "$from" "$bin/piduf.new" && mv "$bin/piduf.new" "$bin/piduf"
cp "$here/icons/piduf.svg" "$share/icons/hicolor/scalable/apps/piduf.svg"
cat > "$share/applications/piduf.desktop" <<D
[Desktop Entry]
Type=Application
Name=Piduf
Comment=Ler e imprimir PDF
Exec="$bin/piduf" %F
Icon=piduf
Categories=Office;Viewer;
MimeType=application/pdf;
StartupWMClass=piduf
D
update-desktop-database "$share/applications" 2>/dev/null || true
echo "PDF antes: $(gio mime application/pdf | head -1)"
[ "$1" = "--default" ] && gio mime application/pdf piduf.desktop >/dev/null
kbuildsycoca6 >/dev/null 2>&1 || true
echo "PDF agora: $(gio mime application/pdf | head -1)"
