<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/branding/logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/branding/logo-light.svg">
    <img alt="DroidBridge" src="assets/branding/logo.svg" width="520">
  </picture>

  <p><strong>Your Android storage, connected to your Mac.</strong></p>

  <p>
    An open-source macOS USB MTP engine, background RPC service, native desktop browser, and add-on for
    <a href="https://github.com/gelenmedya/rustyfiles">RustyFiles</a>.
  </p>
</div>

---

DroidBridge lets macOS users browse and manage Android phone storage directly over USB using the Media Transfer Protocol (MTP). It follows the same three-crate daemon architecture as [HyperDownload](https://github.com/gelenmedya/hyperdownload): a pure-Rust MTP engine (`db-mtp-engine`), a local loopback JSON-RPC service (`droidbridge`), and a standalone GPUI window (`droidbridge-window`) alongside a Swift/AppKit host adapter for [RustyFiles](https://github.com/gelenmedya/rustyfiles).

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
- **Standalone macOS UI (`droidbridge-window`) & RustyFiles integration**: glass/dark/light GPUI desktop browser sharing a single `droidbridge serve` process via `host.json`, plus direct sidebar, breadcrumb, and Status Center integration inside RustyFiles.

## Architecture Overview

```mermaid
flowchart LR
    USB["Android Device (USB MTP)"] <-->|"Bulk / Control USB (nusb)"| Engine["db-mtp-engine<br/>Sessions · VirtualPaths · Transfers"]
    Engine <--> Daemon["droidbridge serve<br/>127.0.0.1:0 · HTTP Guard · JSON-RPC 2.0"]
    Daemon -->|"Atomic 0600"| RpcFile["rpc.json & options.json"]
    Standalone["droidbridge-window (GPUI + rf-ui)"] <-->|"POST /jsonrpc (token:...)"| Daemon
    RustyFiles["RustyFiles macOS Host<br/>Sidebar · DroidBridgePage · StatusCenter"] <-->|"POST /jsonrpc (token:...)"| Daemon
    RustyFiles -->|"host.json"| Standalone
```

Detailed design notes, security invariants, and JSON-RPC schemas live in [docs/architecture.md](docs/architecture.md) and [docs/security-model.md](docs/security-model.md).

## Technology Stack

| Layer | Implementation |
| :--- | :--- |
| MTP / USB Transport | Rust `2024` (`>= 1.90`), `mtp-rs` `0.43.1`, `nusb` |
| Service & Local RPC | `tokio`, `axum` `0.8`, `serde_json`, `getrandom` |
| Standalone macOS UI | `gpui` / `rf-gpui`, `rf-ui`, `font-kit` CoreText, `ureq` |
| RustyFiles Host Adapter | Swift 6 / AppKit (`DroidBridge.swift`, `DroidBridgePage.swift`) |
| Bundling & Tooling | `scripts/package-macos.sh`, CoreGraphics `.icns` generator (`scripts/make_icon.swift`), GitHub Actions |

## System Requirements

- **Operating System**: macOS (tested locally on Apple Silicon / Darwin 27.3; release packaging targets Apple Silicon `aarch64-apple-darwin` and Intel `x86_64-apple-darwin`).
- **Android Device**: USB cable capable of data transfer, unlocked phone set to **File Transfer / Android Auto (MTP)** mode.
- **For RustyFiles Add-on UI**: RustyFiles macOS build including the host adapter ([docs/rustyfiles-integration.md](docs/rustyfiles-integration.md)).

## Installation

### Via RustyFiles (Recommended when host support is present)

1. Open **RustyFiles → Settings → Add-ons**.
2. Install **DroidBridge** (for local pre-release testing before the upstream marketplace entry lands, see [docs/installation.md](docs/installation.md)).
3. Connect your Android phone over USB and switch it to **File Transfer (MTP)**.
4. Select your device in the RustyFiles sidebar or click **Open DroidBridge**.

### Standalone Build & Archives

- Automated release archives (`droidbridge-<version>-macos-arm64.zip`, `droidbridge-<version>-macos-x64.zip`) are produced by `.github/workflows/release.yml` when tagged (`v*`).
- Unpack `DroidBridge.app` to `/Applications` or launch it from your RustyFiles add-on folder. See [docs/installation.md](docs/installation.md) and [docs/code-signing-and-notarization.md](docs/code-signing-and-notarization.md) for current ad-hoc vs Developer ID signing status.

## Build from Source & Development Setup

```sh
# Run unit and virtual-MTP/RPC tests
cargo test --workspace --locked

# Build headless daemon and macOS GPUI UI
cargo build --release --locked -p droidbridge -p droidbridge-window

# Launch the standalone UI (auto-spawns `droidbridge serve` if not running)
cargo run -p droidbridge-window
```

Full setup, cross-compilation (`x86_64-apple-darwin`), and RustyFiles local manifest instructions are in [docs/development.md](docs/development.md).

## Usage

1. Connect your Android device via USB.
2. Unlock the phone and tap the USB notification → **File transfer / Android Auto**.
3. Click your device in **DroidBridge** (or in the **RustyFiles** sidebar) to select **Internal shared storage** (or SD storage if exposed).
4. Double-click folders to navigate, drag files onto the window (or click **Upload**) to copy to the phone, and double-click or right-click files to download to `~/Downloads`, rename, or delete.

If `droidbridge` is already running inside RustyFiles, launching `DroidBridge.app` automatically discovers the shared `rpc.json` via `host.json` so both UIs share one USB MTP session cleanly.

## Troubleshooting

Quick fixes for common issues (phone stuck in MIDI/Charge-only mode, `ExclusiveAccess` USB contention, Gatekeeper on unsigned builds, and leftover CloudStorage entries) are covered in [docs/troubleshooting.md](docs/troubleshooting.md).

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

- Packaging & CI/signing workflow: [docs/release-process.md](docs/release-process.md) and [docs/code-signing-and-notarization.md](docs/code-signing-and-notarization.md).
- Marketplace metadata template: [docs/addons-entry.json](docs/addons-entry.json) (validated by [scripts/verify-addons-entry.py](scripts/verify-addons-entry.py)).
- Planned milestones (USB stability first, followed by Wi-Fi transport and UX improvements): [ROADMAP.md](ROADMAP.md) & [CHANGELOG.md](CHANGELOG.md).

## Contributing & Support

- Questions or setup help: [SUPPORT.md](SUPPORT.md)
- Contribution workflow: [CONTRIBUTING.md](CONTRIBUTING.md)
- Community expectations: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)

## License & Acknowledgements

Licensed under the [MIT License](LICENSE). See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for bundled/linked upstream crates (`mtp-rs`, `nusb`, `axum`, `tokio`, `rf-ui`, `rf-gpui`, Lucide icons). Inspired by [HyperDownload](https://github.com/gelenmedya/hyperdownload) and built for [RustyFiles](https://github.com/gelenmedya/rustyfiles).
