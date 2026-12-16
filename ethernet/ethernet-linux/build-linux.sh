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

echo "[1/3] Building release binary + deb"
( cd "$HERE/src-tauri" && cargo tauri build --bundles deb )

BUNDLE="$TARGET_DIR/release/bundle"
DEB="$(find "$BUNDLE/deb" -maxdepth 1 -name '*.deb' | head -n1 || true)"
[ -n "${DEB:-}" ] && cp -f "$DEB" "$OUT/Ethernet-Linux-x64.deb"

echo "[2/3] Packing portable tar.gz + thin AppImage"
STAGE="$(mktemp -d)/ethernet-v$VERSION-linux-x64"
mkdir -p "$STAGE/client/electron" "$STAGE/themes" "$STAGE/plugins" "$STAGE/wallpapers"
cp "$TARGET_DIR/release/ethernet" "$STAGE/ethernet"
cp -r "$ROOT/client/dist" "$STAGE/client/dist"
for f in loader.js notifications.html notifications.js tray-menu.html tray-menu.js; do
  cp "$ROOT/client/electron/$f" "$STAGE/client/electron/$f"
done
cp -f "$ROOT"/themes/*.css "$STAGE/themes/" 2>/dev/null || true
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
cat > "$STAGE/install-desktop.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$(readlink -f "$0")")" && pwd)"
APP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICON_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/128x128/apps"
mkdir -p "$APP_DIR" "$ICON_DIR"
cp -f "$DIR/ethernet.png" "$ICON_DIR/ethernet.png"
cat > "$APP_DIR/ethernet.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Ethernet
Comment=Ethernet Telegram Desktop
Path=$DIR
Exec="$DIR/start.sh" %u
Icon=$ICON_DIR/ethernet.png
Terminal=false
StartupNotify=true
Categories=Network;InstantMessaging;
DESKTOP
chmod +x "$APP_DIR/ethernet.desktop"
if [ -d "$HOME/Desktop" ]; then
  cp -f "$APP_DIR/ethernet.desktop" "$HOME/Desktop/Ethernet.desktop"
  chmod +x "$HOME/Desktop/Ethernet.desktop"
fi
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APP_DIR" || true
echo "Installed Ethernet launcher to $APP_DIR/ethernet.desktop"
EOF
chmod +x "$STAGE/ethernet" "$STAGE/start.sh" "$STAGE/Ethernet.desktop" "$STAGE/install-desktop.sh"
tar -C "$(dirname "$STAGE")" -czf "$OUT/ethernet-v$VERSION-linux-x64.tar.gz" "$(basename "$STAGE")"

APPDIR="$(mktemp -d)/Ethernet.AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib/ethernet/client/electron" "$APPDIR/usr/lib/ethernet/themes"
cp "$STAGE/ethernet" "$APPDIR/usr/bin/ethernet"
cp -r "$STAGE/client/dist" "$APPDIR/usr/lib/ethernet/client/dist"
cp -f "$STAGE"/client/electron/* "$APPDIR/usr/lib/ethernet/client/electron/"
cp -f "$STAGE"/themes/*.css "$APPDIR/usr/lib/ethernet/themes/" 2>/dev/null || true
cp "$STAGE/ethernet-settings.json" "$APPDIR/usr/lib/ethernet/ethernet-settings.json"
[ -f "$STAGE/ethernet.ico" ] && cp "$STAGE/ethernet.ico" "$APPDIR/usr/lib/ethernet/ethernet.ico"
cp "$STAGE/ethernet.png" "$APPDIR/usr/lib/ethernet/ethernet.png"
cp "$STAGE/ethernet.png" "$APPDIR/ethernet.png"
cp "$STAGE/ethernet.png" "$APPDIR/.DirIcon"
cat > "$APPDIR/Ethernet.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Ethernet
Comment=Ethernet Telegram Desktop
Exec=ethernet
Icon=ethernet
Terminal=false
Categories=Network;InstantMessaging;
EOF
cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
HERE="$(dirname "$(readlink -f "$0")")"
export WEBKIT_DISABLE_DMABUF_RENDERER="${WEBKIT_DISABLE_DMABUF_RENDERER:-1}"
exec "$HERE/usr/bin/ethernet" "$@"
EOF
chmod +x "$APPDIR/usr/bin/ethernet" "$APPDIR/AppRun" "$APPDIR/Ethernet.desktop"
APPIMAGETOOL="/tmp/appimagetool-x86_64.AppImage"
if [ ! -x "$APPIMAGETOOL" ]; then
  curl -fsSL "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage" -o "$APPIMAGETOOL"
  chmod +x "$APPIMAGETOOL"
fi
ARCH=x86_64 "$APPIMAGETOOL" --appimage-extract-and-run "$APPDIR" "$OUT/Ethernet-Linux-x64.AppImage"
chmod +x "$OUT/Ethernet-Linux-x64.AppImage"

echo "[3/3] Checksums"
( cd "$OUT" && : > checksums-linux.sha256 && for f in Ethernet-Linux-x64.AppImage Ethernet-Linux-x64.deb ethernet-v$VERSION-linux-x64.tar.gz; do
    [ -f "$f" ] && sha256sum "$f" >> checksums-linux.sha256
  done; cat checksums-linux.sha256 )
echo "Done: $OUT"
