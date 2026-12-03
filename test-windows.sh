#!/usr/bin/env bash
set -euo pipefail

echo "Inspecionando janela ativa no KDE Plasma (Ctrl+C para sair)..."
while true; do
  cls="$(kdotool getactivewindow getwindowclassname 2>/dev/null || echo 'N/A')"
  title="$(kdotool getactivewindow getwindowname 2>/dev/null || echo 'N/A')"
  printf '[%s] class="%s" | title="%s"\n' "$(date +%H:%M:%S)" "$cls" "$title"
  sleep 2
done
