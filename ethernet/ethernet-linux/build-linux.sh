#!/usr/bin/env bash
# Builds Ethernet for Linux x64: portable tar.gz + AppImage (+ deb).
# Usage: ./build-linux.sh [VERSION] [OUT_DIR]
# Requires: Rust, tauri-cli (cargo install tauri-cli --locked), WebKitGTK 4.1 dev libs,
#           and a built frontend in ../client/dist (cd ../client && npm ci && npm run app:build).
set -euo pipefail

VERSION="${1:-3.0.0}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
OUT="${2:-$HERE/release}"
TARGET_DIR="${CARGO_TARGET_DIR:-$HERE/src-tauri/target}"
export CARGO_TARGET_DIR="$TARGET_DIR"
export APPIMAGE_EXTRACT_AND_RUN=1
export NO_STRIP=1

[ -f "$ROOT/client/dist/index.html" ] || { echo "client/dist is missing - build the frontend first"; exit 1; }
mkdir -p "$OUT"

echo "[1/3] Building release binary + AppImage + deb"
( cd "$HERE/src-tauri" && cargo tauri build --bundles appimage,deb )

BUNDLE="$TARGET_DIR/release/bundle"
APPIMAGE="$(find "$BUNDLE/appimage" -maxdepth 1 -name '*.AppImage' | head -n1)"
DEB="$(find "$BUNDLE/deb" -maxdepth 1 -name '*.deb' | head -n1 || true)"
[ -n "$APPIMAGE" ] && cp -f "$APPIMAGE" "$OUT/Ethernet-Linux-x64.AppImage" && chmod +x "$OUT/Ethernet-Linux-x64.AppImage"
[ -n "${DEB:-}" ] && cp -f "$DEB" "$OUT/Ethernet-Linux-x64.deb"

echo "[2/3] Packing portable tar.gz"
STAGE="$(mktemp -d)/ethernet-v$VERSION-linux-x64"
mkdir -p "$STAGE/client/electron" "$STAGE/themes" "$STAGE/plugins" "$STAGE/wallpapers"
cp "$TARGET_DIR/release/ethernet" "$STAGE/ethernet"
cp -r "$ROOT/client/dist" "$STAGE/client/dist"
for f in loader.js notifications.html notifications.js tray-menu.html tray-menu.js; do
  cp "$ROOT/client/electron/$f" "$STAGE/client/electron/$f"
done
cp "$ROOT/themes/eth.css" "$ROOT/themes/telegram-desktop.css" "$STAGE/themes/"
cp "$ROOT/ethernet-settings.json" "$STAGE/ethernet-settings.json"
cp "$ROOT/ethernet.ico" "$STAGE/ethernet.ico" 2>/dev/null || true
cp "$HERE/src-tauri/icons/128x128.png" "$STAGE/ethernet.png"
touch "$STAGE/plugins/.gitkeep" "$STAGE/wallpapers/.gitkeep"
cat > "$STAGE/start.sh" <<'EOF'
#!/usr/bin/env bash
cd "$(dirname "$(readlink -f "$0")")"
exec ./ethernet "$@"
EOF
cat > "$STAGE/Ethernet.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Ethernet
Comment=Ethernet Telegram Desktop
Exec=sh -c 'cd "$(dirname "%k")" && exec ./ethernet'
Icon=ethernet
Terminal=false
Categories=Network;InstantMessaging;
EOF
cat > "$STAGE/release-manifest.json" <<EOF
{ "format": "ethernet-release-v1", "version": "$VERSION", "platform": "linux-x64" }
EOF
chmod +x "$STAGE/ethernet" "$STAGE/start.sh"
tar -C "$(dirname "$STAGE")" -czf "$OUT/ethernet-v$VERSION-linux-x64.tar.gz" "$(basename "$STAGE")"

echo "[3/3] Checksums"
( cd "$OUT" && : > checksums-linux.sha256 && for f in Ethernet-Linux-x64.AppImage Ethernet-Linux-x64.deb ethernet-v$VERSION-linux-x64.tar.gz; do
    [ -f "$f" ] && sha256sum "$f" >> checksums-linux.sha256
  done; cat checksums-linux.sha256 )
echo "Done: $OUT"
