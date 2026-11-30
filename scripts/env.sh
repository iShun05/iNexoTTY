# Uso: source scripts/env.sh
# libghostty-vt 0.2.2 exige Zig 0.15.2 (brew install zig@0.15).
export PATH="$(brew --prefix zig@0.15)/bin:$PATH"
# Fuera de Documentos para evitar atributos extendidos que rompen la firma.
if [ -z "${CARGO_TARGET_DIR:-}" ] && [ -d "$HOME/Documents/Entorno_Temporal/Claude" ]; then
  CARGO_TARGET_DIR="$HOME/Documents/Entorno_Temporal/Claude/inexotty-target"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
