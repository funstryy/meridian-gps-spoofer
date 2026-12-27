#!/usr/bin/env bash
set -euo pipefail

APP_NAME="Meridian GPS Spoofer by Cashout PT. 5"
EXEC_NAME="MeridianGPSSpoofer"
DMG_NAME="Meridian-GPS-Spoofer-by-Cashout-PT5-macOS.dmg"
ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
DIST_DIR="$ROOT_DIR/dist/macos"
APP_BUNDLE="$DIST_DIR/${APP_NAME}.app"
STAGING_DIR="$DIST_DIR/dmg-staging"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "Error: Building a native macOS .app and .dmg requires macOS (swiftc + MapKit SDK + hdiutil)."
  echo "Run this script on a Mac, or trigger .github/workflows/build-dmg.yml on GitHub Actions (macos-14)."
  exit 1
fi

echo "==> [1/5] Building Rust native static library (libmeridian_ffi.a)..."
cd "$ROOT_DIR"
ARCH="$(uname -m)"
if [[ "$ARCH" == "arm64" ]]; then
  RUST_TARGET="aarch64-apple-darwin"
else
  RUST_TARGET="x86_64-apple-darwin"
fi
rustup target add "$RUST_TARGET" >/dev/null 2>&1 || true
cargo build --release -p meridian-ffi --target "$RUST_TARGET"
LIB_DIR="$ROOT_DIR/target/$RUST_TARGET/release"

echo "==> [2/5] Compiling 100% native Swift + AppKit + MapKit binary..."
rm -rf "$DIST_DIR"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

swiftc \
  -O \
  -import-objc-header "$ROOT_DIR/crates/meridian-ffi/include/meridian_ffi.h" \
  "$ROOT_DIR/macos/MeridianApp/Sources/RustBridge.swift" \
  "$ROOT_DIR/macos/MeridianApp/Sources/JoystickView.swift" \
  "$ROOT_DIR/macos/MeridianApp/Sources/MainWindowController.swift" \
  "$ROOT_DIR/macos/MeridianApp/Sources/main.swift" \
  -L "$LIB_DIR" \
  -lmeridian_ffi \
  -framework AppKit \
  -framework MapKit \
  -framework CoreLocation \
  -framework Foundation \
  -o "$APP_BUNDLE/Contents/MacOS/$EXEC_NAME"

echo "==> [3/5] Generating macOS .icns icon and bundle metadata..."
python3 "$ROOT_DIR/packaging/macos/generate_icon.py" "$DIST_DIR/Meridian.iconset"
iconutil -c icns "$DIST_DIR/Meridian.iconset" -o "$APP_BUNDLE/Contents/Resources/Meridian.icns"
cp "$ROOT_DIR/packaging/macos/Info.plist" "$APP_BUNDLE/Contents/Info.plist"
printf 'APPL????' > "$APP_BUNDLE/Contents/PkgInfo"

# Optional ad-hoc code sign so macOS Gatekeeper runs cleanly locally
codesign --force --deep --sign - "$APP_BUNDLE" || true

echo "==> [4/5] Staging drag-and-drop .dmg installer layout..."
mkdir -p "$STAGING_DIR"
cp -R "$APP_BUNDLE" "$STAGING_DIR/"
ln -s /Applications "$STAGING_DIR/Applications"

echo "==> [5/5] Building compressed .dmg installer ($DMG_NAME)..."
hdiutil create \
  -volname "$APP_NAME" \
  -srcfolder "$STAGING_DIR" \
  -ov \
  -format UDZO \
  "$DIST_DIR/$DMG_NAME"

echo ""
echo "Success! Native macOS installer ready at:"
echo "  $DIST_DIR/$DMG_NAME"
