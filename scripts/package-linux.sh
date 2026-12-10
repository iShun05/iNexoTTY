#!/bin/bash
# Empaqueta inexotty-<versión>-linux-<arquitectura>.tar.gz con su SHA256SUMS. Requiere Zig 0.15.2.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\([0-9]*\.[0-9]*\)\.[0-9]*"$/\1/p' Cargo.toml | head -1)
[ -n "$version" ] || { echo "no se encontró la versión" >&2; exit 1; }
cargo build --release --locked -p tty-app
name="inexotty-$version-linux-$(uname -m)"
out="${CARGO_TARGET_DIR:-target}/dist"
stage="$out/$name"
rm -rf "$stage"; mkdir -p "$stage"
cp "${CARGO_TARGET_DIR:-target}/release/inexotty" "$stage/"
cp packaging/linux/inexotty.desktop packaging/shell-integration.bash packaging/shell-integration.zsh assets/logo.png THIRD_PARTY.md LICENSE "$stage/"
tar -C "$out" -czf "$out/$name.tar.gz" "$name"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "listo: $out/$name.tar.gz"
