#!/bin/bash
# Empaqueta iNexoTTY.app y su ZIP. Con --install la copia en /Applications.
# Firma: INEXOTTY_SIGN_IDENTITY (huella o nombre); sin ella, firma local «ad hoc».
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/env.sh

version=$(sed -n 's/^version = "\([0-9]*\.[0-9]*\)\.[0-9]*"$/\1/p' Cargo.toml | head -1)
[ -n "$version" ] || { echo "no se encontró la versión" >&2; exit 1; }
cargo build --release --locked -p tty-app

out="$CARGO_TARGET_DIR/bundle"
app="$out/iNexoTTY.app"
[ ! -e "$app" ] || mv "$app" "$HOME/.Trash/iNexoTTY-build-$(date +%s).app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$out/AppIcon.iconset"
cp "$CARGO_TARGET_DIR/release/inexotty" "$app/Contents/MacOS/inexotty"

for size in 16 32 128 256 512; do
  sips -z $size $size assets/logo.png --out "$out/AppIcon.iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z $double $double assets/logo.png --out "$out/AppIcon.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$out/AppIcon.iconset" -o "$app/Contents/Resources/AppIcon.icns"
sed "s/@VERSION@/$version/g" packaging/Info.plist > "$app/Contents/Info.plist"
cp packaging/Credits.rtf packaging/shell-integration.zsh THIRD_PARTY.md LICENSE "$app/Contents/Resources/"
plutil -lint "$app/Contents/Info.plist" >/dev/null

xattr -cr "$app"
codesign --force --options runtime --entitlements packaging/inexotty.entitlements --sign "${INEXOTTY_SIGN_IDENTITY:--}" "$app"
codesign --verify --deep --strict "$app"
ditto -c -k --norsrc --noextattr --keepParent "$app" "$out/iNexoTTY.zip"
(cd "$out" && shasum -a 256 iNexoTTY.zip > iNexoTTY.zip.sha256)
echo "listo: $out/iNexoTTY.zip (v$version)"

if [ "${1:-}" = "--install" ]; then
  if pgrep -f '/Applications/iNexoTTY.app/Contents/MacOS' >/dev/null; then
    echo "cierra iNexoTTY antes de instalar" >&2; exit 1
  fi
  [ ! -e /Applications/iNexoTTY.app ] || mv /Applications/iNexoTTY.app "$HOME/.Trash/iNexoTTY-anterior-$(date +%s).app"
  ditto --norsrc --noextattr "$app" /Applications/iNexoTTY.app
  codesign --verify --deep --strict /Applications/iNexoTTY.app
  # Solo debe quedar la copia instalada.
  mv "$app" "$HOME/.Trash/iNexoTTY-build-$(date +%s).app"
  echo "instalada en /Applications/iNexoTTY.app"
fi
