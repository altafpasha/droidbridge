# DroidBridge — Repository Research & Dependency Evaluation Report

Date: 2026-12-28

This report documents direct source-code findings from inspecting `gelenmedya/hyperdownload`, `gelenmedya/rustyfiles`, and `vdavid/mtp-rs` (`v0.43.1`).

---

## 1. HyperDownload (`gelenmedya/hyperdownload`)

### 1.1 Workspace & Crate Organisation
Inspected: `Cargo.toml`, `crates/hd-engine/Cargo.toml`, `crates/hyperdownload/Cargo.toml`, `crates/hd-window/Cargo.toml`.

- Root `Cargo.toml` uses `resolver = "3"`, `edition = "2024"`, `license = "MIT"`, `publish = false`.
- Crates are split strictly by responsibility:
  - `crates/hd-engine`: pure transfer engine library (`Download`, `Request`, `Phase`, `Status`, `Limit`) with minimal dependencies (`ureq`, `serde`, `serde_json`, `sha2`).
  - `crates/hd-torrent`: protocol/session engine (`Engine`, `EngineConfig`, `Seeding`, HTTP streaming routes).
  - `crates/hyperdownload`: background daemon / CLI executable (`main.rs`, `hub.rs`, `rpc.rs`, `host.rs`, `options.rs`, `launch.rs`, `notify.rs`, `tray.rs`, `register.rs`). Uses `tokio` (`full`) and `axum = "0.8"`.
  - `crates/hd-window`: separate GUI desktop executable (`hyperdownload-window` binary), communicating with `hyperdownload` exclusively over loopback JSON-RPC (`client.rs`) and sharing `rf-ui` / patched `gpui` (`gelenmedya/rf-gpui` rev `99997d0a547bdcf5295c26cd5b29f4f0e21166e0`).

### 1.2 Service Startup, Discovery (`rpc.json`), Auth, and Shutdown
Inspected: `crates/hyperdownload/src/main.rs`, `crates/hyperdownload/src/rpc.rs`, `crates/hyperdownload/src/host.rs`, `crates/hd-window/src/client.rs`.

- **Startup**: `hyperdownload serve [--data <folder>] [--downloads <folder>]` binds `tokio::net::TcpListener::bind(("127.0.0.1", 0)).await` for a dynamic free loopback port.
- **Secret generation**: `secret()` generates 32 cryptographically random bytes via `getrandom::fill` formatted as 64 lowercase hex characters.
- **Atomic `rpc.json`**: `write_rpc_file()` serializes `{"port": port, "token": token, "pid": std::process::id(), "version": env!("CARGO_PKG_VERSION")}` into `rpc.json.tmp` and atomically renames it to `rpc.json` inside `--data`.
- **Client discovery (`hd-window/src/client.rs`, `host.rs`)**:
  - Reads `host.json` beside the executable (`{"data": ..., "downloads": ..., "rustyfiles": ...}`) with OS-appropriate defaults.
  - Reads `rpc.json`, tests reachability (note: HyperDownload issue 35 explicitly warns not to delete `rpc.json` or spawn a second daemon when an active engine times out under heavy load; check `TcpStream::connect` or treat timeout as alive).
  - If no running daemon answers, removes stale `rpc.json`, spawns `<engine> serve --data <data>`, and polls `rpc.json` every 150 ms up to 15 s.
- **Request security (`guard()` / `check_request()`)**:
  - Rejects any request without exactly one `Host` header equal to `127.0.0.1:<port>` or `localhost:<port>` (`403 Forbidden`).
  - Rejects any request carrying `Origin` unless there is a single `Origin` equal to `http://127.0.0.1:<port>` (`403 Forbidden`). Native clients omit `Origin`; malicious web pages carry a foreign `Origin`.
  - Requires authentication token on all calls (`params[0]` `"token:<secret>"` on `/jsonrpc` compared using constant-time byte XOR fold `constant_time_eq`, or `x-hd-token` header / `?token=` query parameter on non-RPC routes).
- **JSON-RPC (`rpc.rs`)**:
  - `POST /jsonrpc`, supports single-object and batch array requests, body limit configured explicitly, JSON-RPC 2.0 envelope with integer/string error codes (`-32700` parse error, app error codes).
- **Shutdown**:
  - Serializes admission via mutex, persists state (`hub.save()`), pauses active transfers cleanly, tears down engine, removes `rpc.json`, and exits.

### 1.3 Persistent Settings & Appearance (`options.rs`, `look.rs`)
- `options.json` in `--data` stores validated user settings (`Options::read` / `Options::change`).
- `hd-window/src/look.rs` resolves `look.json` via `RUSTYFILES_LOOK` env var, fallback two directories above executable (`<addons>/<id>/<version>/../../look.json`), or default system appearance.
- `hd-window/src/main.rs` persists window geometry in `window.json` (`Placement`) clamped to visible display bounds.

### 1.4 Release Packaging (`.github/workflows/release.yml`)
- Triggered on `push: tags: ["v*"]`.
- Builds release binaries per target, stages executables + `LICENSE` + `README.md` + third-party licenses, produces `<name>-<version>-<arch>.zip` and `<zip>.sha256` (`<lowercase_sha256>  <filename>`), and publishes via `gh release create`.

---

## 2. RustyFiles (`gelenmedya/rustyfiles`)

### 2.1 Dual Platform Architecture (Important Finding)
Inspected: `Cargo.toml`, `crates/rf-app/`, `crates/rf-mac/`, `macos/Package.swift`, `macos/build.sh`, `macos/tools/release.sh`, `macos/tools/make-dmg.sh`.

- **Windows/Linux (`crates/rf-app`)** is built in Rust with GPUI (`rf-ui`, `rf-core`, `rf-win`, etc.).
- **macOS (`macos/Sources/RustyFiles` + `crates/rf-mac`)** is a **native Swift/AppKit app** (`Package.swift`, targeting `.macOS("26.0")`, Swift 5 language mode under Xcode/Swift 6 toolchain) linked against `librf_mac.a` via UniFFI (`macos/build.sh`).
- `rf-app` on Windows writes `look.json` (`crates/rf-app/src/addon_look.rs`), supports `--uninstall`, and integrates `hyperdrive` (rclone) as a sidebar virtual filesystem.
- **macOS RustyFiles (`macos/Sources/RustyFiles/`) currently does NOT write `look.json` and does NOT run `--uninstall` on Remove.** `droidbridge-window` should still honor `RUSTYFILES_LOOK` / `look.json` + `--theme` / `--lang` for full compliance with `docs/addons.md`, while defaulting cleanly to native macOS Light/Dark appearance when `look.json` is absent.

### 2.2 Add-on Store & Installation on macOS
Inspected: `addons.json`, `docs/addons.md`, `macos/Sources/RustyFiles/Addons.swift`, `AddonsPage.swift`, `HyperDownload.swift`.

- `addons.json` platform keys for macOS are `"macos-arm64"` and `"macos-x64"` (observed on `hyperdownload` and `inalterm`).
- `Addons.swift`:
  - Fetches `addons.json` (overridable via `RF_ADDONS_MANIFEST` env var pointing to a local file or URL for testing).
  - Verifies archive bytes against `sha256` using CryptoKit.
  - Unpacks zip with `/usr/bin/ditto -x -k` into `~/Library/Application Support/rustyfiles/addons/<id>/<version>/`.
  - Walks the unpacked directory looking for an executable whose filename equals `info.id` (`droidbridge`), and writes `installed.json` (`{"version": "...", "program": "<relative path>"}`).
  - `Addons.app(id)` checks whether `program` sits inside `<Name>.app/Contents/MacOS/<id>`. When true (`inalterm` pattern), `AddonsPage.swift` shows an **Open** button calling `NSWorkspace.shared.openApplication`.
  - When `HyperDownload.connect()` runs, it executes `Addons.program("hyperdownload")` with `["serve", "--data", dataDir.path, "--downloads", downloads.path]`.
  - **Design implication**: Packaging `DroidBridge.app/Contents/MacOS/droidbridge` (with `droidbridge-window` alongside it in `Contents/MacOS/`) satisfies BOTH `Addons.app("droidbridge")` (enabling the **Open** button in Settings → Add-ons) AND `droidbridge serve --data ...` (launched as a headless service by RustyFiles host integration)!

### 2.3 Sidebar, File Browser, and Status Center in macOS RustyFiles
Inspected: `Sidebar.swift`, `BrowserWindowController.swift`, `FileListController.swift`, `StatusCenter.swift`, `HyperDownload.swift`, `HyperDownloadPage.swift`.

- `Sidebar.swift` enumerates `Item.Kind` (`home`, `place`, `pinned`, `cloud`, `drive`, `connect`, `tag`, `tree`, `downloads`, `trash`, `settings`, `header`).
- `BrowserWindowController.swift` and `FileListController.swift` only browse:
  1. Local `file://` URLs via `crates/rf-mac` `Folder`,
  2. Archive inner paths (`ArchivePlace`),
  3. Built-in `rustyfiles:` views (`home`, `settings`, `downloads`, `diskusage`, `search`, `recents`, `tag`, `smart`).
- **Gap**: RustyFiles macOS has **no generic add-on filesystem provider / sidebar device protocol** today. Adding DroidBridge sidebar devices, storage browsing, and Status Center transfers directly inside RustyFiles macOS requires a host-side adapter (`DroidBridge.swift` + sidebar/tab/view hooks in `Sidebar.swift`, `BrowserWindowController.swift`, `FileListController.swift`, `AddonsPage.swift`).
- `StatusCenter.swift` exposes `StatusCenter.shared.add(title:folder:cancel:)` returning a `Card` with `update(done:total:)`, `succeed()`, `cancelled()`, `fail(_:)`, and `pause: ((Bool) -> Void)?`, which maps directly to DroidBridge transfer jobs.

### 2.4 macOS Release Signing & Notarization (`macos/tools/release.sh`, `make-dmg.sh`)
- RustyFiles macOS signs with `Developer ID Application` (`codesign --force --options runtime --timestamp --sign "$ID"`), verifies with `codesign --verify --strict --deep`, notarizes with `xcrun notarytool submit ... --wait`, and staples (`xcrun stapler staple`).
- Without Apple Developer certificates in CI secrets, archives are ad-hoc signed (`codesign --force --sign -`) or unsigned, and macOS Gatekeeper notes must be documented clearly in release notes and documentation.

---

## 3. Rust MTP Library Evaluation (`vdavid/mtp-rs` v0.43.1)

Inspected: `/tmp/ref-repos/mtp-rs/Cargo.toml`, `crates/mtp-rs/Cargo.toml`, `src/lib.rs`, `src/error.rs`, `src/cancel.rs`, `src/mtp/{mod,device,storage,stream,upload,hotplug,error}.rs`, `docs/device-quirks.md`.

| Requirement | Verified Status in `mtp-rs` v0.43.1 | Evidence / Notes |
|---|---|---|
| macOS compatibility | Yes (production-tested) | Pure Rust via `nusb >= 0.2.5`; no `libmtp`/`libusb`/C FFI; handles IOKit `0xe00002ed`/`0xe00002cd` disconnects, `ptpcamerad` `ExclusiveAccess`, unconfigured vendor-class `SetConfiguration`, bulk OUT ZLP. |
| USB discovery | Yes | `MtpDevice::list_devices()`, `list_devices_with_known()`, `watch_devices()` -> `DeviceWatch` (`Arrived` / `Left` with 500 ms settle delay). |
| MTP session handling | Yes | `MtpDevice::builder().timeout(...).answer_wait(...).open_by_serial()` / `open_by_location()`. `reset_by_serial()` / `reset_by_location()` (last-resort USB reset with Android wedge guidance). |
| Storage enumeration | Yes | `device.storages()` -> `Vec<Storage>` (`StorageId`, `StorageInfo` with `description`, `volume_identifier`, `max_capacity`, `free_space`, `access_capability`, `storage_type`, `filesystem_type`), `storage.refresh()`. |
| Directory listing | Yes | `storage.collect_objects_with_cancel(parent, Some(&cancel))`, `list_objects_stream_with_cancel()`, `get_object_info(handle)`. Handles `0xFFFFFFFF` vs `0x00000000` root, Samsung recursive fallback, Xiaomi `GetObjectPropList` quirk. |
| File streaming (download) | Yes | `storage.download(handle, ByteRange::Full)` -> `FileDownload` with `next_chunk()` (~64 KiB chunks, constant RAM), `DownloadPacing::MaxCancelDelay(2s)`. |
| Upload | Yes | `storage.upload_with_progress` / `start_upload` (`NewObjectInfo`, `UploadPacing::KeepDates` / `MaxWindowTime`), streaming `Bytes` chunks without loading file in RAM. |
| Rename, delete, create folder | Yes | `storage.create_folder(parent, name)`, `storage.rename(handle, new_name)`, `storage.delete_with_cancel(handle, cancel)` (UTF-16 254-unit limit pre-checked). |
| Cancellation | Yes | `CancelToken` for listing/delete; `FileDownload::cancel()` uses USB SIC cancel; `Upload` progress `ControlFlow::Break(())` / `FileUpload::cancel()`. |
| Disconnection & errors | Yes | Neutral `mtp::Error` (`Disconnected`, `DeviceReset`, `ExclusiveAccess`, `StaleHandle`, `NotFound`, `AccessDenied`, `StorageFull`, `AlreadyExists`, `NameTooLong`, `Cancelled`, `Timeout`, `NoAnswer`, `NoAnswerAfterData`). |
| Testing without hardware | Yes | `virtual-device` feature provides `mtp_rs::virtual_device` backed by local filesystem, plus `MockTransport`. |
| Maintenance, Licence, MSRV | Active (v0.43.1) | Dual `MIT OR Apache-2.0`; MSRV `1.90`. |

**Decision**: Select **`mtp-rs = "0.43.1"`** (default pure-Rust USB backend on macOS; `virtual-device` enabled only in `dev-dependencies` / test feature for automated integration tests). No `libmtp` or `libusb` FFI needed.
