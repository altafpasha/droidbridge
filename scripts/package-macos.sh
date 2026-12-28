#!/bin/bash
# Packages DroidBridge.app, droidbridge-<version>-macos-<arch>.zip (+ .sha256),
# DroidBridge-<arch>.dmg, and SHA256SUMS.
#
# Usage: scripts/package-macos.sh <target-triple> <arch-label> [out-dir]
set -euo pipefail
cd "$(dirname "$0")/.."

TARGET="${1:-aarch64-apple-darwin}"
ARCH="${2:-macos-arm64}"
OUT_DIR="${3:-dist}"

case "$ARCH" in
    macos-arm64|arm64) DMG_ARCH="arm64" ;;
    macos-x64|x86_64)  DMG_ARCH="x86_64" ;;
    *)                 DMG_ARCH="$ARCH" ;;
esac

VERSION="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
if [ -z "$VERSION" ]; then
    echo "error: could not determine workspace version" >&2
    exit 1
fi

CARGO_BIN="$(command -v cargo || echo "$HOME/.cargo/bin/cargo")"
echo "==> Building droidbridge and droidbridge-window ($TARGET)"
"$CARGO_BIN" build --release --locked --target "$TARGET" -p droidbridge -p droidbridge-window

BIN_DIR="target/$TARGET/release"
STAGE="$OUT_DIR/stage-$ARCH"
APP="$STAGE/DroidBridge.app"
rm -rf "$STAGE"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp "$BIN_DIR/droidbridge" "$APP/Contents/MacOS/droidbridge"
cp "$BIN_DIR/droidbridge-window" "$APP/Contents/MacOS/droidbridge-window"
chmod +x "$APP/Contents/MacOS/droidbridge" "$APP/Contents/MacOS/droidbridge-window"
sed "s/__VERSION__/$VERSION/g" assets/Info.plist > "$APP/Contents/Info.plist"

# Build AppIcon.icns via AppKit/CoreGraphics
if command -v swift >/dev/null 2>&1; then
    swift -module-cache-path /tmp/swift-cache scripts/make_icon.swift assets/branding/icon-source.png "$APP/Contents/Resources/AppIcon.icns"
fi

cp LICENSE README.md PRIVACY.md THIRD-PARTY-NOTICES.md "$STAGE/"

if [ -n "${APPLE_SIGN_IDENTITY:-}" ]; then
    echo "==> Signing DroidBridge.app with Developer ID: $APPLE_SIGN_IDENTITY"
    codesign --force --options runtime --timestamp --sign "$APPLE_SIGN_IDENTITY" "$APP/Contents/MacOS/droidbridge-window"
    codesign --force --options runtime --timestamp --sign "$APPLE_SIGN_IDENTITY" "$APP"
    codesign --verify --strict --deep "$APP"
    if [ -n "${NOTARY_PROFILE:-}" ]; then
        echo "==> Submitting for Apple notarization (profile: $NOTARY_PROFILE)"
        NOTARY_ZIP="$STAGE/notary.zip"
        ditto -c -k --keepParent "$APP" "$NOTARY_ZIP"
        xcrun notarytool submit "$NOTARY_ZIP" --keychain-profile "$NOTARY_PROFILE" --wait
        xcrun stapler staple "$APP"
        xcrun stapler validate "$APP"
        rm -f "$NOTARY_ZIP"
    fi
else
    echo "==> Ad-hoc signing DroidBridge.app (no Developer ID configured)"
    codesign --force --sign - "$APP/Contents/MacOS/droidbridge-window"
    codesign --force --sign - "$APP"
fi

mkdir -p "$OUT_DIR"
ZIP_NAME="droidbridge-${VERSION}-${ARCH}.zip"
ZIP_PATH="$OUT_DIR/$ZIP_NAME"
rm -f "$ZIP_PATH" "$ZIP_PATH.sha256"
ditto -c -k --sequesterRsrc "$STAGE" "$ZIP_PATH"

SHA256="$(shasum -a 256 "$ZIP_PATH" | awk '{print $1}')"
SIZE="$(stat -f%z "$ZIP_PATH")"
printf "%s  %s\n" "$SHA256" "$ZIP_NAME" > "$ZIP_PATH.sha256"

DMG_NAME="DroidBridge-${DMG_ARCH}.dmg"
DMG_PATH="$OUT_DIR/$DMG_NAME"
chmod +x scripts/create-dmg.sh
./scripts/create-dmg.sh "$APP" "$DMG_ARCH" "$DMG_PATH"

(
    cd "$OUT_DIR"
    shopt -s nullglob
    FILES=(DroidBridge-*.dmg droidbridge-*.zip)
    if [ "${#FILES[@]}" -gt 0 ]; then
        shasum -a 256 "${FILES[@]}" > SHA256SUMS
    fi
)

echo "Packaged ZIP: $ZIP_PATH ($SIZE bytes, sha256: $SHA256)"
echo "Packaged DMG: $DMG_PATH ($(stat -f%z "$DMG_PATH") bytes, sha256: $(shasum -a 256 "$DMG_PATH" | awk '{print $1}'))"
