#!/bin/sh
# Installs a release made by ./dev release, for the current user. With --default, also becomes the PDF reader.
set -e
here=$(cd "$(dirname "$0")" && pwd)
from="$here"; [ -f "$from/SHA256SUMS" ] || from="$here/.dev/release"
[ -f "$from/SHA256SUMS" ] || { echo "Nada para instalar. Rode ./dev release antes." >&2; exit 1; }
for f in piduf.bin piduf piduf.svg install.sh scanned; do
  [ -f "$from/$f" ] && [ ! -L "$from/$f" ] && grep -q "  $f\$" "$from/SHA256SUMS" || { echo "Falta $f nesta versão." >&2; exit 1; }
done
(cd "$from" && sha256sum --quiet --strict -c SHA256SUMS) || { echo "Os arquivos mudaram depois da verificação. Não instalei." >&2; exit 1; }
age=$(( ($(date +%s) - $(cat "$from/scanned")) / 86400 ))
[ "$age" -ge 0 ] && [ "$age" -le 7 ] || { echo "A verificação de segurança desta versão tem $age dias (máximo 7). Rode ./dev release de novo." >&2; exit 1; }
for tool in bwrap python3 ipptool cupsfilter busctl; do
  command -v "$tool" >/dev/null || PATH="$PATH:/usr/sbin" command -v "$tool" >/dev/null || { echo "Falta o programa $tool." >&2; exit 1; }
done
ls /usr/lib64/libqpdf.so.3[0-2] >/dev/null 2>&1 || { echo "Falta a biblioteca qpdf-libs." >&2; exit 1; }
bin="$HOME/.local/bin"; lib="$HOME/.local/lib/piduf"; share="${XDG_DATA_HOME:-$HOME/.local/share}"
mkdir -p "$bin" "$lib" "$share/applications" "$share/icons/hicolor/scalable/apps"
# The program first: the launcher is what people start.
install -m 755 "$from/piduf.bin" "$lib/piduf.new" && mv "$lib/piduf.new" "$lib/piduf"
install -m 755 "$from/piduf" "$bin/piduf.new" && mv "$bin/piduf.new" "$bin/piduf"
cp "$from/piduf.svg" "$share/icons/hicolor/scalable/apps/piduf.svg"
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
