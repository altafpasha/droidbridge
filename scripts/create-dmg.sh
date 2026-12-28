#!/bin/bash
# Creates a compressed macOS DMG installer containing DroidBridge.app, an Applications symlink,
# custom drag-and-drop Finder background artwork, and first-launch instructions.
#
# Usage: scripts/create-dmg.sh <path/to/DroidBridge.app> <arch-label> <out-dmg-path>
set -euo pipefail
cd "$(dirname "$0")/.."

APP_SRC="${1:?Usage: scripts/create-dmg.sh <DroidBridge.app> <arch-label> <out.dmg>}"
ARCH_LABEL="${2:?Usage: scripts/create-dmg.sh <DroidBridge.app> <arch-label> <out.dmg>}"
OUT_DMG="${3:?Usage: scripts/create-dmg.sh <DroidBridge.app> <arch-label> <out.dmg>}"

if [ ! -d "$APP_SRC" ]; then
    echo "error: app bundle not found: $APP_SRC" >&2
    exit 1
fi

VOL_NAME="DroidBridge"
OUT_DIR="$(dirname "$OUT_DMG")"
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/droidbridge-dmg.XXXXXX")"
STAGE_DIR="$WORK_DIR/stage"
RW_DMG="$WORK_DIR/temp.dmg"
MOUNT_POINT=""

cleanup() {
    set +e
    if [ -n "$MOUNT_POINT" ] && [ -d "$MOUNT_POINT" ]; then
        hdiutil detach "$MOUNT_POINT" -force >/dev/null 2>&1 || true
    fi
    rm -rf "$WORK_DIR"
}
trap cleanup EXIT

mkdir -p "$OUT_DIR" "$STAGE_DIR/.background"
ditto "$APP_SRC" "$STAGE_DIR/DroidBridge.app"
ln -s /Applications "$STAGE_DIR/Applications"
cp LICENSE "$STAGE_DIR/LICENSE"

cat > "$STAGE_DIR/Install & First-Launch.txt" <<'EOF'
DroidBridge for macOS — Installation & First-Launch Guide
===========================================================

1. Install
   Drag DroidBridge.app into the Applications shortcut in this window.

2. First Launch (Unsigned / Ad-Hoc Signed Build)
   Current community builds are ad-hoc signed without an Apple Developer ID
   notarization ticket. If macOS displays an "unidentified developer" prompt:
   - Control-click (or Right-click) DroidBridge.app inside /Applications
     and choose Open, OR
   - Open System Settings -> Privacy & Security -> click "Open Anyway" for
     DroidBridge after verifying the download SHA-256 against SHA256SUMS.

3. Connecting Your Android Phone
   - Connect your unlocked phone via a data-capable USB cable.
   - Tap the USB notification on Android and select "File transfer / Android Auto"
     (MTP). Charge-only mode cannot expose device storage.
   - If macOS reports ExclusiveAccess / USB busy, close Android File Transfer,
     Image Capture, Photos, or MacDroid and click Refresh in DroidBridge.

4. Architecture & Privacy
   DroidBridge runs 100% locally over USB and 127.0.0.1 with zero telemetry.
   Closing DroidBridge automatically stops its standalone background daemon
   and releases the Android USB MTP interface.
EOF

if command -v swift >/dev/null 2>&1; then
    swift -module-cache-path /tmp/swift-cache scripts/make_dmg_bg.swift "$STAGE_DIR/.background/background.png"
fi

# Calculate generous HFS+ image size (bundle size + 24 MB headroom)
STAGE_KB="$(du -sk "$STAGE_DIR" | awk '{print $1}')"
IMAGE_MB="$(( (STAGE_KB / 1024) + 24 ))"

# Ensure no stale DroidBridge volume collides before creating/mounting RW DMG
detach_droidbridge_volumes() {
    for vol in /Volumes/"$VOL_NAME"*; do
        if [ -d "$vol" ]; then
            hdiutil detach "$vol" -force >/dev/null 2>&1 || true
        fi
    done
}
detach_droidbridge_volumes

# Create a blank RW HFS+ image and populate it explicitly rather than using `-srcfolder`
# (macOS Spotlight/DiskArbitration on CI runners can race `-srcfolder`'s internal unmount with EBUSY).
CREATED=0
for attempt in 1 2 3 4; do
    rm -f "$RW_DMG"
    detach_droidbridge_volumes
    if hdiutil create \
        -size "${IMAGE_MB}m" \
        -volname "$VOL_NAME" \
        -fs HFS+ \
        -fsargs "-c c=64,a=16,e=16" \
        -type UDIF \
        "$RW_DMG" >/dev/null 2>&1; then
        CREATED=1
        break
    fi
    echo "warning: hdiutil create failed on attempt $attempt; retrying..." >&2
    sleep $((attempt * 2))
done
if [ "$CREATED" -ne 1 ]; then
    hdiutil create \
        -size "${IMAGE_MB}m" \
        -volname "$VOL_NAME" \
        -fs HFS+ \
        -fsargs "-c c=64,a=16,e=16" \
        -type UDIF \
        "$RW_DMG"
fi

MOUNT_INFO=""
for attempt in 1 2 3 4; do
    if MOUNT_INFO="$(hdiutil attach -readwrite -noverify -noautoopen "$RW_DMG" 2>/dev/null)"; then
        break
    fi
    sleep $((attempt * 2))
done
MOUNT_POINT="$(echo "$MOUNT_INFO" | awk -F'\t' '/\/Volumes\//{print $NF; exit}')"
if [ -z "$MOUNT_POINT" ] || [ ! -d "$MOUNT_POINT" ]; then
    echo "error: failed to locate mounted DMG volume" >&2
    exit 1
fi
VOL_BASENAME="$(basename "$MOUNT_POINT")"

# Prevent Spotlight from indexing the staging volume and holding open handles on detach
mdutil -i off "$MOUNT_POINT" >/dev/null 2>&1 || true
touch "$MOUNT_POINT/.metadata_never_index" 2>/dev/null || true

ditto "$STAGE_DIR/.background" "$MOUNT_POINT/.background"
ditto "$STAGE_DIR/DroidBridge.app" "$MOUNT_POINT/DroidBridge.app"
ln -s /Applications "$MOUNT_POINT/Applications"
cp "$STAGE_DIR/LICENSE" "$MOUNT_POINT/LICENSE"
cp "$STAGE_DIR/Install & First-Launch.txt" "$MOUNT_POINT/Install & First-Launch.txt"

# Apply Finder drag-and-drop view options when a GUI Finder session is available
if pgrep -x Finder >/dev/null 2>&1; then
    osascript <<APPLESCRIPT || true
with timeout of 30 seconds
    tell application "Finder"
        tell disk "$VOL_BASENAME"
            open
            set current view of container window to icon view
            set toolbar visible of container window to false
            set statusbar visible of container window to false
            set the bounds of container window to {180, 140, 820, 540}
            set viewOptions to the icon view options of container window
            set arrangement of viewOptions to not arranged
            set icon size of viewOptions to 108
            set text size of viewOptions to 13
            if exists file ".background:background.png" then
                set background picture of viewOptions to file ".background:background.png"
            end if
            set position of item "DroidBridge.app" of container window to {175, 195}
            set position of item "Applications" of container window to {465, 195}
            set position of item "Install & First-Launch.txt" of container window to {245, 315}
            set position of item "LICENSE" of container window to {395, 315}
            close
            open
            update without registering applications
            delay 1
            close
        end tell
    end tell
end timeout
APPLESCRIPT
fi

# Hide .background metadata cleanly and detach with retries for CI Spotlight/Finder contention
chflags hidden "$MOUNT_POINT/.background" 2>/dev/null || true
chflags hidden "$MOUNT_POINT/.metadata_never_index" 2>/dev/null || true
sync
DETACHED=0
for attempt in 1 2 3 4; do
    if hdiutil detach "$MOUNT_POINT" >/dev/null 2>&1; then
        DETACHED=1
        break
    fi
    sleep $((attempt * 2))
done
if [ "$DETACHED" -ne 1 ]; then
    hdiutil detach "$MOUNT_POINT" -force >/dev/null
fi
MOUNT_POINT=""

rm -f "$OUT_DMG"
hdiutil convert "$RW_DMG" -format UDZO -imagekey zlib-level=9 -o "$OUT_DMG" >/dev/null
hdiutil verify "$OUT_DMG" >/dev/null

echo "Created DMG ($ARCH_LABEL): $OUT_DMG ($(stat -f%z "$OUT_DMG") bytes)"
