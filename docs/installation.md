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

DroidBridge is an experimental macOS community add-on that provides Android USB MTP file browsing and transfers through the standalone DroidBridge application. RustyFiles can install and launch the standalone application (native in-tab browsing inside RustyFiles is not currently available in the unpatched upstream application):

1. Open **RustyFiles → Settings → Add-ons**.
2. Click **Install** next to **DroidBridge**.
3. RustyFiles downloads `droidbridge-<version>-macos-<arch>.zip`, verifies its SHA-256 digest, and unpacks `DroidBridge.app` into `~/Library/Application Support/rustyfiles/addons/droidbridge/<version>/`.
4. Click **Open** next to **DroidBridge** to launch the standalone `DroidBridge.app` window.

### Testing the Add-on Locally (Unpatched or Patched RustyFiles)

1. Package local archives and DMGs:
   ```sh
   ./scripts/package-macos.sh aarch64-apple-darwin macos-arm64 dist
   ```
2. Launch RustyFiles pointing `RF_ADDONS_MANIFEST` at the community feed (`https://raw.githubusercontent.com/altafpasha/droidbridge/main/addon/addons.json`) or a local manifest JSON containing `file:///.../dist/droidbridge-0.1.1-macos-arm64.zip` and its SHA-256/size, then install and open **DroidBridge** from **Settings → Add-ons**.
3. (Optional, separate host integration work) To test the proposed native sidebar/tab integration, build RustyFiles with [rustyfiles-macos-host-adapter.patch](../addon/rustyfiles-macos-host-adapter.patch) before launching.

## Preferences & Temporary Runtime State

DroidBridge stores user preferences (`options.json`), saved window geometry (`window.json`), and temporary daemon discovery state (`rpc.json`) locally:

- **Standalone application** (DMG install or direct launch outside RustyFiles): `~/Library/Application Support/DroidBridge`
- **RustyFiles-hosted application** (installed via RustyFiles **Settings → Add-ons**): `~/Library/Application Support/rustyfiles/droidbridge`

`rpc.json` holds the ephemeral loopback port, 256-bit bearer token, and daemon PID as temporary runtime state and is removed during normal shutdown (`db.shutdown` on window quit, `SIGINT`, or `SIGTERM`).

## Uninstalling

- **Standalone DMG install**: Quit DroidBridge (this sends `db.shutdown`, stops its background daemon, removes `rpc.json`, and releases USB MTP), move `/Applications/DroidBridge.app` to Trash, and optionally remove `~/Library/Application Support/DroidBridge`.
- **RustyFiles add-on**: Inside **RustyFiles → Settings → Add-ons**, click **Remove** next to **DroidBridge**, and optionally remove `~/Library/Application Support/rustyfiles/droidbridge` if you also want to clear saved preferences (`options.json`, `window.json`).
- DroidBridge writes no launch agents, kernel extensions, or system drivers.
