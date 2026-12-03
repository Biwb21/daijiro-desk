#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [[ -x "$SCRIPT_DIR/daijiro-desk" ]]; then
  BIN="$SCRIPT_DIR/daijiro-desk"
elif [[ -x "$SCRIPT_DIR/target/release/daijiro-desk" ]]; then
  BIN="$SCRIPT_DIR/target/release/daijiro-desk"
else
  echo "Binário não encontrado. Rode 'cargo build --release' antes de executar ./install-linux.sh."
  exit 1
fi

ICON_SRC="$SCRIPT_DIR/assets/icon.png"
[[ -f "$SCRIPT_DIR/icon.png" ]] && ICON_SRC="$SCRIPT_DIR/icon.png"

mkdir -p "$HOME/.local/bin" \
         "$HOME/.local/share/applications" \
         "$HOME/.local/share/icons/hicolor/256x256/apps"

install -m 755 "$BIN" "$HOME/.local/bin/daijiro-desk"
if [[ -f "$ICON_SRC" ]]; then
  install -m 644 "$ICON_SRC" "$HOME/.local/share/icons/hicolor/256x256/apps/daijiro-desk.png"
fi

cat <<DESKTOP > "$HOME/.local/share/applications/daijiro-desk.desktop"
[Desktop Entry]
Type=Application
Name=Daijiro Desk
Comment=Companheiro de foco em Rust (Escrita, Leitura e Estudo)
Exec=$HOME/.local/bin/daijiro-desk
Icon=daijiro-desk
Terminal=false
Categories=Utility;Education;
StartupWMClass=daijiro-desk
DESKTOP

command -v update-desktop-database >/dev/null 2>&1 && \
  update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true

echo "Daijiro Desk instalado! Já aparece no menu de aplicativos do seu sistema."
