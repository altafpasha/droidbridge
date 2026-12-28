# DroidBridge — Technical Architecture Specification

## 1. Overview & Workspace Layout

DroidBridge is an independently installable RustyFiles add-on for macOS (Apple Silicon `aarch64-apple-darwin` and Intel `x86_64-apple-darwin`) enabling Android USB MTP browsing and file management. Following `gelenmedya/hyperdownload`, it separates the protocol engine, background service daemon, and desktop UI into three workspace crates:

```text
droidbridge/
├── Cargo.toml
├── Cargo.lock
├── README.md
├── LICENSE
├── PRIVACY.md
├── assets/
├── crates/
│   ├── db-mtp-engine/       # Pure MTP/USB domain, sessions, virtual paths, transfers, tests
│   ├── droidbridge/         # Headless daemon + CLI, JSON-RPC 2.0 server, rpc.json, persistence
│   └── droidbridge-window/  # Standalone macOS desktop UI (GPUI + rf-ui or native AppKit/GPUI)
├── docs/
│   ├── research-report.md
│   ├── architecture.md
│   └── superpowers/plans/
├── tests/                   # Workspace integration tests
└── .github/workflows/
    └── release.yml          # Tagged macOS release builds + SHA-256 + GitHub Releases
```

---

## 2. `db-mtp-engine` Architecture

### 2.1 Responsibilities
- USB Android device discovery (`list_devices`, `watch_devices` hotplug stream).
- Device connection, unlock/MTP-mode state classification, session lifecycle, and safe disconnect/reconnect recovery.
- Storage volume enumeration and refresh (`StorageId`, `StorageInfo`).
- Stable application-level identifiers (see §2.2) instead of persisting volatile MTP `ObjectHandle`s.
- Directory listing (`list`, `stat`), `create_directory`, `rename`, `delete` (including recursive folder deletion with cancellation).
- Streaming file downloads and uploads with bounded chunk buffers (~64–256 KiB), progress metrics (bytes, speed, ETA), and cancellation.
- Transfer queue & state machine (`queued`, `running`, `completed`, `failed`, `cancelled`) with concurrency serialization per device (MTP devices execute one transaction at a time; `mtp-rs` paces windowed transfers so directory listings interleave cleanly).

### 2.2 Stable Application-Level Identifiers & Path Model
Android MediaProvider re-keys `ObjectHandle` values on media rescan, and handles are strictly session-local (`u32`). DroidBridge uses:

- **Device ID**: Stable string `<serial>` when USB serial is non-empty and unique; fallback `usb:<vendor_id>:<product_id>:<location_id>` if serial is absent or duplicated.
- **Storage Key**: Normalized storage identifier `<storage_id:08x>` paired with `volume_identifier` / `description`.
- **Canonical Virtual Path**: `<storage_key>/<segment1>/<segment2>/...` (e.g. `00010001/DCIM/Camera/IMG_001.jpg`).
  - Path validation rejects empty segments, `.` / `..`, NUL bytes, backslashes, control characters, and names exceeding 254 UTF-16 code units (`mtp_rs::MAX_NAME_UNITS`).
  - A session-scoped path-to-handle cache (`RwLock<HashMap<(StorageId, String), ObjectHandle>>`) accelerates lookups and is automatically invalidated and re-resolved on `mtp_rs::Error::StaleHandle`.

### 2.3 Device State & Error Mapping
Each discovered device exposes an explicit connection/readiness state:
- `available`: USB MTP interface detected, not yet opened.
- `connecting`: opening MTP session.
- `ready`: session open; if `storages.is_empty()` on Android, flagged `locked_or_no_storage` with actionable user guidance ("Unlock your Android phone and select File Transfer / MTP in USB preferences").
- `exclusive_access`: `ptpcamerad` / Image Capture / Android File Transfer / another app holds exclusive USB access (`Error::ExclusiveAccess`).
- `disconnected`: cable unplugged or `Error::Disconnected`.
- `error`: recoverable error message; `DeviceReset` triggers quiet idle-spaced reconnect rather than immediate retry hammering.

### 2.4 Abstraction Boundary for Testing
`db-mtp-engine` defines a clean async `MtpBackend` / `DeviceManager` over `mtp-rs`:
- Production builds use `mtp-rs` USB backend (`NusbTransport` via `MtpDevice::list_devices`, `watch_devices`, `MtpDevice::builder()`).
- Integration tests use `mtp-rs`'s `virtual-device` backend (or an in-process trait test double for unit tests of the transfer state machine and path resolver) behind explicit `cfg(test)` / test feature gates. Hardware verification is reported separately and never conflated with virtual-device tests.

---

## 3. `droidbridge` Daemon & JSON-RPC 2.0 Architecture

### 3.1 CLI Contract & Subcommands
Matches HyperDownload conventions plus RustyFiles macOS expectations:
- `droidbridge serve [--data <dir>] [--downloads <dir>]` — starts headless JSON-RPC daemon.
- `droidbridge [--theme <system|light|dark|black>] [--lang <code>] [--settings] [--device <id>]` — launches `droidbridge-window` (via `execv` on Unix inside the `.app` bundle so LaunchServices/Open sees the GUI app directly).
- `droidbridge --uninstall` — cleans up any external state outside the add-on folder (currently none persisted outside Application Support; exits 0 cleanly).
- `droidbridge --version` — prints version and exits 0.

### 3.2 Loopback Server, `rpc.json`, and Security Guard
Mirrors `hyperdownload/crates/hyperdownload/src/main.rs` and `rpc.rs`:
- Binds strictly to `127.0.0.1:0` (`Ipv4Addr::LOCALHOST`).
- Generates 32 random bytes (`getrandom::fill`) -> 64-char hex `token`.
- Writes `<data>/rpc.json.tmp` with `0600` permissions on Unix and atomically renames to `<data>/rpc.json`:
  ```json
  { "port": 54321, "token": "<64-hex>", "pid": 12345, "version": "0.1.0" }
  ```
- HTTP `guard` middleware:
  1. Single `Host` header strictly matching `127.0.0.1:<port>` or `localhost:<port>` (`403 Forbidden` otherwise).
  2. If `Origin` header is present, single `Origin` strictly matching `http://127.0.0.1:<port>` (`403 Forbidden` otherwise — blocks malicious websites even if they guess port).
  3. On `/jsonrpc`, `params[0]` MUST be `"token:<secret>"` verified with constant-time comparison (`constant_time_eq`). Exception: `system.listMethods` may be queried or we require token everywhere except `system.listMethods` (matching `hyperdownload/src/rpc.rs`); even safer, check `db.getVersion` requires token just like `aria2.getVersion` in `hyperdownload`.
  4. Request body size bounded (e.g., 4 MiB for JSON-RPC control payloads; file transfers stream directly between local filesystem paths and USB MTP without base64 over HTTP).
- Clean shutdown (`db.shutdown` RPC or `SIGINT`/`SIGTERM`): cancels active transfers gracefully, closes MTP sessions, saves `options.json`, removes `rpc.json` (only if `pid` matches ours), exits 0.

### 3.3 JSON-RPC Methods & Error Codes
All authenticated methods expect `"token:<secret>"` as `params[0]`, followed by either positional or structured object params (`params[1]`).

Standard JSON-RPC codes + DroidBridge codes:
- `-32700`: Parse error
- `-32600`: Invalid request
- `-32601`: Method not found
- `-32602`: Invalid params / path validation failure
- `-32001`: Unauthorized
- `-32010`: Device not found
- `-32011`: Device not connected / locked / no storage
- `-32012`: Device busy / exclusive access (`ptpcamerad` etc.)
- `-32013`: Device disconnected
- `-32020`: Object / path not found
- `-32021`: Already exists
- `-32022`: Access denied / read-only / name too long
- `-32023`: Storage full
- `-32030`: Transfer not found
- `-32040`: MTP operation error

Methods:
- **Service**: `system.listMethods`, `db.getVersion`, `db.getState`, `db.getOptions`, `db.setOptions`, `db.shutdown`
- **Device**: `db.listDevices`, `db.getDevice`, `db.refreshDevices`, `db.connect`, `db.disconnect`
- **Storage**: `db.listStorages`
- **Filesystem**: `db.list`, `db.stat`, `db.createDirectory`, `db.rename`, `db.delete`
- **Transfers**: `db.upload`, `db.download`, `db.getTransfer`, `db.listTransfers`, `db.cancelTransfer`, `db.clearFinishedTransfers`

### 3.4 Persistent Settings (`options.json`)
Stored atomically in `<data>/options.json`:
- `default_download_dir`: optional local folder path (defaults to `~/Downloads`).
- `conflict_policy`: `"rename" | "overwrite" | "skip"` (default `"rename"` or `"fail"` — let's support `"fail"`, `"rename"`, `"skip"`, `"overwrite"`).
- `preserve_timestamps`: `bool` (default `true`).
- `auto_connect`: `bool` (default `true`).
- `show_hidden_files`: `bool` (default `false`).

---

## 4. `droidbridge-window` UI Architecture

- Separate executable (`droidbridge-window`) following `hd-window` architecture:
  - `client.rs`: reads `host.json` / default macOS Application Support path (`~/Library/Application Support/DroidBridge`), discovers/spawns `droidbridge serve`, calls JSON-RPC over loopback `127.0.0.1` (`ureq` with proxy disabled & zero redirects).
  - `look.rs`: reads `RUSTYFILES_LOOK` / `look.json` when present, falls back to macOS system appearance (Light/Dark), typography, and palette tokens.
  - `launch.rs`: parses `--theme`, `--lang`, `--settings`, `--device <id>`.
  - `model.rs`: device list, storage tabs, current path & breadcrumbs, file entries (name, kind, size, modified), selection, transfer queue rows, banner/error state.
  - `view.rs` / `window`: clean macOS file-manager experience using `gpui` + `rf-ui` (matching `hd-window`!) — let's validate `rf-ui` + `rf-gpui` compilation on macOS in Phase 1; if `rf-gpui` compiles cleanly on macOS arm64/x64, we reuse `rf-ui` directly just like `hd-window`! (And if `rf-gpui` has any macOS build issue against current Xcode/macOS 27 SDK, we have a clear documented fallback: native Swift/AppKit or `gpui` crate version fix, tested immediately in Phase 1!)

---

## 5. RustyFiles macOS Host Integration

- **Packaging layout inside zip (`droidbridge-<version>-macos-<arch>.zip`)**:
  - `DroidBridge.app/Contents/MacOS/droidbridge` (main entrypoint: handles `serve`, `--uninstall`, `--version`, or `execv`s `droidbridge-window`)
  - `DroidBridge.app/Contents/MacOS/droidbridge-window` (UI executable)
  - `DroidBridge.app/Contents/Info.plist` & `Contents/Resources/AppIcon.icns`
  - `LICENSE`, `README.md`, `PRIVACY.md`, `THIRD-PARTY-NOTICES.md`
  - Why: RustyFiles `Addons.swift` searches recursively for executable named `droidbridge` (`info.id`), and `Addons.app("droidbridge")` detects `.app/Contents/MacOS/droidbridge` so Settings → Add-ons shows **Open** AND host code can run `droidbridge serve --data ...`.
- **Host-side adapter in `rustyfiles` (`macos/Sources/RustyFiles/`)**:
  - `DroidBridge.swift`: manages `droidbridge serve` lifecycle (`~/Library/Application Support/rustyfiles/droidbridge`), `rpc.json` discovery, JSON-RPC client, periodic device polling when installed, and Status Center transfer tracking.
  - `Sidebar.swift`: adds a `Devices` / `Android` sidebar section (or items under Drives) listing live connected DroidBridge devices ONLY when DroidBridge is installed and at least one device is present (never fake entries).
  - `BrowserWindowController.swift` + `FileListController.swift` + `DroidBridgeView.swift`: navigates `rustyfiles:droidbridge/<deviceId>/<storageId>/<path>` tabs with breadcrumbs, storage picker, folder listing, Upload (via `NSOpenPanel` or drag-and-drop), Download (to local folder / Downloads via `NSSavePanel` or drag/action), New Folder, Rename, Delete, and Refresh, with every transfer registered in `StatusCenter.shared`.
- Notice: We keep `Ferry` and `HyperDownload` completely untouched!

---

## 6. Release, Signing, Notarization & Marketplace

- GitHub Actions workflow `.github/workflows/release.yml` on tag `v*`:
  - Matrix: `aarch64-apple-darwin` (`macos-arm64`, runner `macos-latest`) and `x86_64-apple-darwin` (`macos-x64`, cross-compiled or `macos-15-intel` / universal target).
  - Bundles `DroidBridge.app`, `LICENSE`, `README.md`, `PRIVACY.md`, `THIRD-PARTY-NOTICES.md` into `droidbridge-<version>-macos-arm64.zip` and `droidbridge-<version>-macos-x64.zip` plus `.sha256` files.
  - Supports optional Developer ID signing + `xcrun notarytool` when secrets are configured, falling back transparently to ad-hoc signing (`codesign --force --sign -`) and documenting exact Gatekeeper/signing status.
- `addons.json` entry prepared ONLY once a real release tag/artifacts exist, using actual URLs, sizes, and SHA-256 checksums.
