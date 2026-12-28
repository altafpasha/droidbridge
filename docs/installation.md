# Installation Guide

## Option 1: macOS DMG Installer (Recommended for Standalone Use)

1. Download the installer matching your Mac from [GitHub Releases](https://github.com/altafpasha/droidbridge/releases):
   - **Apple Silicon (`M1`/`M2`/`M3`/`M4`+)**: `DroidBridge-arm64.dmg` (macOS 13.0+)
   - **Intel Mac (`x86_64`)**: `DroidBridge-x86_64.dmg` (macOS 13.0+)
   - Optional checksum verification:
     ```sh
     shasum -a 256 -c SHA256SUMS --ignore-missing
     ```
2. Open the downloaded `.dmg` and drag **DroidBridge.app** onto **Applications**.
3. Eject the **DroidBridge** disk image.

### First-Launch Security Warning (Unsigned / Ad-Hoc Signed Builds)

Community builds packaged without Apple Developer ID credentials are **ad-hoc signed** (`codesign --force --sign -`) and are **not** Apple-notarized. When launching a downloaded build for the first time, macOS Gatekeeper may block it as coming from an unidentified developer:

1. Verify the downloaded DMG checksum against `SHA256SUMS`.
2. Open **Applications**, **Control-click (or Right-click) `DroidBridge.app` → Open**, then confirm **Open**.
3. On newer macOS versions where Right-click → Open is deferred to Settings, click **Done** on the dialog, open **System Settings → Privacy & Security**, scroll to **DroidBridge**, and click **Open Anyway**.

Do **not** disable Gatekeeper (`spctl --master-disable`) system-wide; per-app authorization preserves macOS security protections.

## Option 2: Install as a RustyFiles Add-on

Once the release is merged into `gelenmedya/rustyfiles` `addons.json` (alongside the macOS host adapter):

1. Open **RustyFiles → Settings → Add-ons**.
2. Click **Install** next to **DroidBridge**.
3. RustyFiles downloads `droidbridge-<version>-macos-<arch>.zip`, verifies its SHA-256 digest, unpacks `DroidBridge.app`, and starts monitoring USB Android devices.

### Testing RustyFiles Integration Locally

1. Package local archives and DMGs:
   ```sh
   ./scripts/package-macos.sh aarch64-apple-darwin macos-arm64 dist
   ```
2. Build RustyFiles with [rustyfiles-macos-host-adapter.patch](rustyfiles-macos-host-adapter.patch).
3. Launch RustyFiles pointing `RF_ADDONS_MANIFEST` at the community feed (`https://raw.githubusercontent.com/altafpasha/droidbridge/main/addon/addons.json`) or a local manifest JSON containing `file:///.../dist/droidbridge-0.1.1-macos-arm64.zip` and its SHA-256/size, then install **DroidBridge** from **Settings → Add-ons**.

## Uninstalling

- **Standalone DMG install**: Quit DroidBridge (this automatically stops its standalone background daemon and releases USB MTP), move `/Applications/DroidBridge.app` to Trash, and optionally remove `~/Library/Application Support/DroidBridge`.
- **RustyFiles add-on**: Inside **RustyFiles → Settings → Add-ons**, click **Uninstall** next to **DroidBridge**, or remove `~/Library/Application Support/rustyfiles/droidbridge`.
- DroidBridge writes no launch agents, kernel extensions, or system drivers.
