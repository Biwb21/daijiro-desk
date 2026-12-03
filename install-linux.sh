#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [[ -x "$SCRIPT_DIR/desktop-companion" ]]; then
  BIN="$SCRIPT_DIR/desktop-companion"
elif [[ -x "$SCRIPT_DIR/target/release/desktop-companion" ]]; then
  BIN="$SCRIPT_DIR/target/release/desktop-companion"
else
  echo "Binário não encontrado. Rode 'cargo build --release' antes de executar ./install-linux.sh."
  exit 1
fi

ICON_SRC="$SCRIPT_DIR/assets/icon.png"
[[ -f "$SCRIPT_DIR/icon.png" ]] && ICON_SRC="$SCRIPT_DIR/icon.png"

mkdir -p "$HOME/.local/bin" \
         "$HOME/.local/share/applications" \
         "$HOME/.local/share/icons/hicolor/256x256/apps"

install -m 755 "$BIN" "$HOME/.local/bin/central-do-leo"
if [[ -f "$ICON_SRC" ]]; then
  install -m 644 "$ICON_SRC" "$HOME/.local/share/icons/hicolor/256x256/apps/central-do-leo.png"
fi

cat <<DESKTOP > "$HOME/.local/share/applications/central-do-leo.desktop"
[Desktop Entry]
Type=Application
Name=Central do Léo
Comment=Companheiro de foco em Rust (Escrita, Leitura e Estudo)
Exec=$HOME/.local/bin/central-do-leo
Icon=central-do-leo
Terminal=false
Categories=Utility;Education;
StartupWMClass=desktop-companion
DESKTOP

command -v update-desktop-database >/dev/null 2>&1 && \
  update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true

echo "Central do Léo instalada! Já aparece no menu de aplicativos do seu sistema."
