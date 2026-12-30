<div align="center">
  <img src="assets/branding/icon.png" alt="DroidBridge Logo" width="128">

  <h1>DroidBridge</h1>

  <p><strong>Your Android storage, connected to your Mac.</strong></p>

  <p>
    An open-source macOS USB MTP engine, background RPC service, native desktop browser, and add-on for
    <a href="https://github.com/gelenmedya/rustyfiles">RustyFiles</a>.
  </p>

  <p>
    <a href="https://droidbridge.codesec.me"><strong>Website</strong></a> ·
    <a href="https://droidbridge.codesec.me/docs/">Documentation</a> ·
    <a href="https://droidbridge.codesec.me/download/">Download</a> ·
    <a href="https://github.com/altafpasha/droidbridge/releases/tag/v0.1.1">v0.1.1 Release</a>
  </p>
</div>

---

DroidBridge lets macOS users browse and manage Android phone storage directly over USB using the Media Transfer Protocol (MTP). It separates a pure-Rust MTP engine (`db-mtp-engine`), a local loopback JSON-RPC service (`droidbridge`), and a standalone GPUI window (`droidbridge-window`). DroidBridge is an experimental macOS community add-on for [RustyFiles](https://github.com/gelenmedya/rustyfiles) that provides Android USB MTP file browsing and transfers through the standalone DroidBridge application; RustyFiles can install and launch the standalone application. Native in-tab browsing inside RustyFiles is not currently available in the unpatched upstream application (a separate host adapter proposal is documented in [docs/rustyfiles-integration.md](docs/rustyfiles-integration.md)).

## Preview

<p align="center">
  <img src="assets/branding/preview-rustyfiles.png" alt="DroidBridge running inside RustyFiles showing a OnePlus 13R over USB MTP" width="900">
</p>

> Captured on macOS with a physical **OnePlus 13R** connected over USB in File Transfer (MTP) mode inside RustyFiles (`droidbridge-host` branch).

## Key Features

- **USB MTP discovery & hotplug** (`db-mtp-engine`): detects Android MTP interfaces automatically via `mtp-rs` (`nusb`), classifies locked / charging / non-MTP vs ready devices, and flags exclusive USB interface contention (`ptpcamerad`, Image Capture, Photos, or third-party tools).
- **Safe storage browsing & CRUD**: enumerates internal storage and SD volumes (when exposed by the device), lists directories with sizes and timestamps, creates folders, and renames or deletes files/folders using canonical virtual paths (`<storage_key>/<path>`) rather than volatile MTP handles.
- **Streaming file transfers & cancellation**: chunked upload/download streaming (without buffering whole large files in RAM), duplicate conflict policies (`fail`, `rename`, `overwrite`, `skip`), live speed/ETA reporting, and mid-transfer cancellation with `.dbpart` temporary cleanup.
- **Authenticated loopback daemon (`droidbridge`)**: binds `127.0.0.1:0`, writes `0600` `rpc.json` discovery metadata, guards HTTP requests against foreign `Host`/`Origin` headers, verifies 256-bit bearer tokens in constant time, and cleans up `rpc.json` on shutdown.
- **Standalone macOS UI (`droidbridge-window`)**: glass/dark/light GPUI desktop browser sharing a single `droidbridge serve` process, following RustyFiles' `look.json` theme/language when installed via RustyFiles.

## Architecture Overview

```mermaid
flowchart LR
    USB["Android Device (USB MTP)"] <-->|"Bulk / Control USB (nusb)"| Engine["db-mtp-engine<br/>Sessions · VirtualPaths · Transfers"]
    Engine <--> Daemon["droidbridge serve<br/>127.0.0.1:0 · HTTP Guard · JSON-RPC 2.0"]
    Daemon -->|"Atomic 0600"| RpcFile["rpc.json & options.json"]
    Standalone["droidbridge-window (GPUI + rf-ui)"] <-->|"POST /jsonrpc (token:...)"| Daemon
    RustyFiles["Proposed RustyFiles Host<br/>Sidebar · DroidBridgePage · StatusCenter"] <-->|"POST /jsonrpc (token:...)"| Daemon
    RustyFiles -->|"host.json"| Standalone
```

Detailed design notes, security invariants, and JSON-RPC schemas live in [docs/architecture.md](docs/architecture.md) and [docs/security-model.md](docs/security-model.md).

## Technology Stack

| Layer | Implementation |
| :--- | :--- |
| MTP / USB Transport | Rust `2024` (`>= 1.90`), `mtp-rs` `0.43.1`, `nusb` |
| Service & Local RPC | `tokio`, `axum` `0.8`, `serde_json`, `getrandom` |
| Standalone macOS UI | `gpui` / `rf-gpui`, `rf-ui`, `font-kit` CoreText, `ureq` |
| RustyFiles Host Adapter (Separate PR) | Swift 6 / AppKit (`DroidBridge.swift`, `DroidBridgePage.swift`) |
| Bundling & Tooling | `scripts/package-macos.sh`, CoreGraphics `.icns` generator (`scripts/make_icon.swift`), GitHub Actions |

## System Requirements

- **Operating System**: macOS 13.0 or newer (`aarch64-apple-darwin` Apple Silicon tested locally; `x86_64-apple-darwin` Intel cross-compiled).
- **Android Device**: USB cable capable of data transfer, unlocked phone set to **File Transfer / Android Auto (MTP)** mode.
- **Separate RustyFiles Host Integration Proposal**: Native in-tab browsing is not currently available in unpatched upstream RustyFiles; see [docs/rustyfiles-integration.md](docs/rustyfiles-integration.md) for the separate host adapter proposal.

## Download

Download the latest release (`v0.1.1`) from the [DroidBridge Download Page](https://droidbridge.codesec.me/download/) or [GitHub Releases](https://github.com/altafpasha/droidbridge/releases/tag/v0.1.1):

| Mac Architecture | Standalone Installer (DMG) | RustyFiles Add-on Archive (ZIP) |
| :--- | :--- | :--- |
| Apple Silicon (`arm64`) | `DroidBridge-arm64.dmg` | `droidbridge-0.1.1-macos-arm64.zip` |
| Intel (`x86_64`) | `DroidBridge-x86_64.dmg` | `droidbridge-0.1.1-macos-x64.zip` |
| Checksums | `SHA256SUMS` | `.sha256` sidecars |

## Installation & First Launch

### Standalone macOS App (`DroidBridge.app`)

1. Download `DroidBridge-arm64.dmg` (Apple Silicon) or `DroidBridge-x86_64.dmg` (Intel) and verify `SHA256SUMS`:
   ```sh
   shasum -a 256 -c SHA256SUMS --ignore-missing
   ```
2. Open the `.dmg` and drag **DroidBridge.app** into **Applications**.
3. **First-launch security note (unsigned / ad-hoc builds)**:
   Current releases are ad-hoc signed without an Apple Developer ID notarization ticket ([docs/code-signing-and-notarization.md](docs/code-signing-and-notarization.md)). On first launch, macOS Gatekeeper may warn about an unidentified developer:
   - Open **Applications**, **Control-click (or Right-click) `DroidBridge.app` → Open**, then confirm **Open**, **or**
   - Open **System Settings → Privacy & Security → Open Anyway** for **DroidBridge**.
   - Do **not** disable Gatekeeper system-wide (`spctl --master-disable`).

### Via RustyFiles Add-on Store

1. Open **RustyFiles → Settings → Add-ons** (see [docs/installation.md](docs/installation.md)).
2. Click **Install** next to **DroidBridge** — RustyFiles downloads `droidbridge-<version>-macos-<arch>.zip`, verifies its SHA-256 digest, and unpacks `DroidBridge.app` into `~/Library/Application Support/rustyfiles/addons/droidbridge/<version>/`.
3. Click **Open** to launch the standalone `DroidBridge.app` window (native in-tab browsing is not currently available in unpatched upstream RustyFiles).

## Build from Source & Package DMG

```sh
# Run unit and virtual-MTP/RPC tests
cargo test --workspace --locked

# Build release binaries
cargo build --release --locked -p droidbridge -p droidbridge-window

# Launch standalone UI (auto-spawns `droidbridge serve` and shuts it down on quit)
cargo run -p droidbridge-window

# Build DroidBridge.app, ZIP archive, DroidBridge-arm64.dmg, and dist/SHA256SUMS
./scripts/package-macos.sh aarch64-apple-darwin macos-arm64 dist
```

Cross-compilation (`x86_64-apple-darwin`) and RustyFiles local manifest setup are documented in [docs/development.md](docs/development.md).

## Usage

1. Connect your Android device via USB.
2. Unlock the phone and tap the USB notification → **File transfer / Android Auto**.
3. Click your device in **DroidBridge** to select **Internal shared storage** (or SD storage if exposed).
4. Double-click folders to navigate, drag files onto the window (or click **Upload**) to copy to the phone, and double-click or right-click files to download to `~/Downloads`, rename, or delete.

When launched standalone (`/Applications/DroidBridge.app`), preferences (`options.json`, `window.json`) and temporary runtime state (`rpc.json`) live in `~/Library/Application Support/DroidBridge`. When installed and launched through RustyFiles **Settings → Add-ons**, they live in `~/Library/Application Support/rustyfiles/droidbridge`. `rpc.json` is temporary runtime state and is cleaned up during normal shutdown (`db.shutdown` on quit, `SIGINT`, or `SIGTERM`).

## Troubleshooting

- **Phone stuck locked or in Charging/MIDI mode**: Unlock the screen, tap the USB notification, and switch to **File transfer / Android Auto (MTP)**, then click **Refresh**.
- **`ExclusiveAccess` / USB busy**: macOS only allows one MTP client at a time (`ptpcamerad`, Image Capture, Photos, Android File Transfer, or MacDroid). Quit conflicting apps and click **Refresh**.
- **Gatekeeper warning on downloaded `.dmg`**: Verify `SHA256SUMS`, then use **Right-click → Open** or **System Settings → Privacy & Security → Open Anyway** rather than disabling Gatekeeper.
- **More fixes**: See [docs/troubleshooting.md](docs/troubleshooting.md) for daemon port, orphaned CloudStorage entry cleanup, and detailed USB recovery steps.

## Security & Privacy

- DroidBridge runs **100% locally** over USB and `127.0.0.1` with **no telemetry, cloud accounts, or external network requests**.
- See [PRIVACY.md](PRIVACY.md), [SECURITY.md](SECURITY.md), and [docs/security-model.md](docs/security-model.md).

## Testing & Verification Status

| Suite | Scope & Status |
| :--- | :--- |
| `db-mtp-engine` unit + virtual MTP tests | Automated unit tests + `mtp-rs` `virtual-device` CRUD, >10 MiB streaming, cancel, and disconnect tests. |
| `droidbridge` integration tests | Loopback RPC HTTP guard, constant-time bearer auth, `rpc.json` & `options.json` persistence, virtual MTP flows. |
| `droidbridge-window` unit tests | CLI flag parsing, `look.json` light/dark/glass resolution, breadcrumbs, size/date formatting. |
| Physical USB hardware check | Tested on **OnePlus 13R** (`78bb1215`) on macOS `arm64`: discovery, storage `00010001`, 88-entry list, CRUD, 128 KiB & 64 MiB SHA-256 transfers, rename conflict handling, mid-transfer cancel, and live RustyFiles browsing. |
| Not yet hardware-tested | Physical mid-transfer USB cable pull, dual internal+microSD card devices, and broad multi-OEM/Android-version compatibility matrix (`x86_64` macOS runtime untested locally). |

See [docs/hardware-verification.md](docs/hardware-verification.md) for the complete test log and checklist.

## Packaging, Release & Roadmap

- Official website & documentation portal: [droidbridge.codesec.me](https://droidbridge.codesec.me) ([Docs](https://droidbridge.codesec.me/docs/))
- Packaging & CI/signing workflow: [docs/release-process.md](docs/release-process.md) and [docs/code-signing-and-notarization.md](docs/code-signing-and-notarization.md).
- Marketplace metadata template: [docs/addons-entry.json](docs/addons-entry.json) (validated by [scripts/verify-addons-entry.py](scripts/verify-addons-entry.py)).
- Planned milestones (USB stability first, followed by Wi-Fi Connect, ADB Bridge, and UX improvements — see [Coming Soon](https://droidbridge.codesec.me/#coming-soon)): [ROADMAP.md](ROADMAP.md) & [CHANGELOG.md](CHANGELOG.md).

## Contributing & Support

- Questions or setup help: [SUPPORT.md](SUPPORT.md)
- Contribution workflow: [CONTRIBUTING.md](CONTRIBUTING.md)
- Community expectations: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)

## License & Acknowledgements

Licensed under the [MIT License](LICENSE). See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for bundled/linked upstream crates (`mtp-rs`, `nusb`, `axum`, `tokio`, `rf-ui`, `rf-gpui`, Lucide icons). Built for [RustyFiles](https://github.com/gelenmedya/rustyfiles).
