#!/bin/sh
# Bancos sin ventana, reproducibles. Uso: scripts/bench.sh [MB]   (por defecto 200)
# Con Zig instalado mide también Ghostty; sin él, solo Alacritty. El arranque y la comparación
# con la app de Ghostty siguen en scripts/medir.py (solo macOS, con ventana).
set -eu
MB=${1:-200}
FEATURES=""; ENGINES="alacritty"
if command -v zig >/dev/null 2>&1; then ENGINES="alacritty ghostty"; else FEATURES="--no-default-features"; fi
cargo build --release -p tty-bench $FEATURES >/dev/null
BIN=${CARGO_TARGET_DIR:-target}/release/tty-bench
FILE=$(mktemp); trap 'rm -f "$FILE"' EXIT
# Mismo contenido que "color": líneas con SGR de 16, 256 y 24 bits.
awk -v mb="$MB" 'BEGIN{for(i=0;i<mb*1048576/70;i++)printf "\033[1;3%dm%08d\033[0m \033[38;5;%dmnivel\033[38;2;%d;120;40m valor\033[0m listo\r\n",i%8,i,i%256,i%256}' > "$FILE"
echo "# $(uname -sm) · $MB MB · $(date -u +%FT%TZ)"
$BIN alacritty pty "$FILE"
for e in $ENGINES; do
  $BIN "$e" caudal
  $BIN "$e" memoria
  $BIN "$e" motor "$FILE"
  [ "$e" = ghostty ] && $BIN ghostty sesion "$FILE"
done
