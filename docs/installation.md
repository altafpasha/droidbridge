# Installation Guide

## Option 1: Install as a RustyFiles Add-on

Once a release tag is published on `altafpasha/droidbridge` and `addons.json` is merged in `gelenmedya/rustyfiles` (alongside the macOS host adapter):

1. Open **RustyFiles → Settings → Add-ons**.
2. Click **Install** next to **DroidBridge**.
3. RustyFiles downloads the macOS archive matching your CPU (`macos-arm64` on Apple Silicon or `macos-x64` on Intel), verifies its SHA-256 digest, unpacks `DroidBridge.app`, and starts monitoring USB Android devices.

### Testing Locally Before Upstream Merge

1. Package the bundle locally:
   ```sh
   ./scripts/package-macos.sh aarch64-apple-darwin macos-arm64 dist
   ```
2. Build RustyFiles with [rustyfiles-macos-host-adapter.patch](rustyfiles-macos-host-adapter.patch).
3. Launch RustyFiles pointing `RF_ADDONS_MANIFEST` at a manifest JSON containing `file:///.../dist/droidbridge-0.1.0-macos-arm64.zip` and its SHA-256/size, then install **DroidBridge** from **Settings → Add-ons**.

## Option 2: Standalone `DroidBridge.app`

1. Build or extract `DroidBridge.app` from `droidbridge-<version>-macos-<arch>.zip`.
2. Drag `DroidBridge.app` into `/Applications`.
3. Double-click `DroidBridge.app` (or run `/Applications/DroidBridge.app/Contents/MacOS/droidbridge`).

## Gatekeeper & Code Signing Note

Local builds without Apple Developer ID credentials are **ad-hoc signed** (`codesign --force --sign -`). If macOS Gatekeeper blocks opening an unsigned/ad-hoc downloaded zip, review [code-signing-and-notarization.md](code-signing-and-notarization.md) or authorize the local bundle intentionally via System Settings → Privacy & Security after verifying its SHA-256 checksum.

## Uninstalling

- Inside **RustyFiles → Settings → Add-ons**, click **Uninstall** next to **DroidBridge**, **or** remove `DroidBridge.app` and `~/Library/Application Support/DroidBridge` (or `~/Library/Application Support/rustyfiles/droidbridge`).
- DroidBridge writes no launch agents, kernel extensions, or system drivers.
