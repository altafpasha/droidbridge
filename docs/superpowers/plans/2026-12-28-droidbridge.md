# DroidBridge Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build DroidBridge, a production-quality macOS Rust application and RustyFiles add-on for browsing and managing Android storage over USB MTP.

**Architecture:** Three-crate Rust workspace (`db-mtp-engine`, `droidbridge`, `droidbridge-window`) modeled on `gelenmedya/hyperdownload`, paired with a minimal macOS host adapter in `gelenmedya/rustyfiles`. Pure-Rust `mtp-rs` (`nusb`) powers USB MTP; loopback-only authenticated JSON-RPC 2.0 (`rpc.json`) connects the UI and RustyFiles to the daemon.

**Tech Stack:** Rust (`edition = "2024"` / MSRV 1.90+), `mtp-rs` 0.43.1 (`nusb`), `tokio`, `axum` 0.8, `serde`/`serde_json`, `getrandom`, `ureq`, `gpui` + `rf-ui` (or validated macOS UI fallback), Swift/AppKit (RustyFiles host adapter).

**Spec:** `docs/architecture.md` and `docs/research-report.md`

## Global Constraints

- Platform: macOS (`aarch64-apple-darwin`, `x86_64-apple-darwin`).
- Real MTP backend: `mtp-rs` (`nusb`) — never claim hardware MTP works without real device verification.
- Loopback-only JSON-RPC on `127.0.0.1:0`, random 32-byte hex token, atomic `rpc.json` write, `Host` + `Origin` + token guard.
- Stable application-level IDs & canonical paths (never persist raw MTP `ObjectHandle`s).
- Streaming file transfers (~64–256 KiB buffers) — never load whole files into RAM.
- Do not break Ferry or HyperDownload in RustyFiles.
- Never invent checksums, release URLs, or hardware test results.

## Review Focus

- **USB cable pulled mid-transfer / device sleep**: transfer cancels cleanly, session marked disconnected, `rpc.json` remains healthy for other devices, reconnect recovers without stale handles.
- **Locked Android phone / Charging-only USB mode**: device appears with `locked_or_no_storage` state and clear actionable message rather than crashing or hanging.
- **`ptpcamerad` exclusive access on macOS**: `Error::ExclusiveAccess` surfaces distinct error code (`-32012`) and clear guidance ("Quit Image Capture / Photos / Android File Transfer or unplug and replug").
- **Path traversal & oversized MTP names**: paths containing `..`, NUL, `\\`, or >254 UTF-16 units rejected at validation before hitting USB transport.
- **Malicious local browser page hitting `127.0.0.1:<port>`**: rejected with `403 Forbidden` on foreign `Origin` or non-loopback `Host`, and `-32001 Unauthorized` without constant-time token match.

---

### Phase 1: Workspace & Dependency Validation
- [ ] Create workspace `Cargo.toml`, `crates/db-mtp-engine`, `crates/droidbridge`, `crates/droidbridge-window`, `LICENSE`, `README.md`, `PRIVACY.md`.
- [ ] Validate `mtp-rs = "0.43.1"` and `gpui` / `rf-ui` compilation on macOS `aarch64-apple-darwin`.
- [ ] Initialize git repo and verify `cargo check --workspace`.

### Phase 2: USB Device Discovery & MTP Sessions (`db-mtp-engine`)
- [ ] TDD: Write unit tests for device ID generation, virtual path canonicalization/validation, UTF-16 name length check, and error classification.
- [ ] Implement `MtpEngine` wrapping `mtp-rs` (`list_devices`, `watch_devices`, `connect`, `disconnect`, `storages`, auto-recovery on `StaleHandle`/`DeviceReset`).
- [ ] Integration tests using `mtp-rs`'s `virtual-device` backend (discovery, connect, storage enumeration, disconnect handling).

### Phase 3: Storage Browsing & File Operations (`db-mtp-engine`)
- [ ] TDD: Write unit tests for transfer state machine, progress/speed tracking, cancellation, and conflict naming.
- [ ] Implement `list`, `stat`, `create_directory`, `rename`, `delete` (recursive folder delete with `CancelToken`), streaming `download`, and streaming `upload`.
- [ ] Integration tests against `virtual-device`: directory CRUD, large-file streaming (verifying bounded memory / exact SHA-256), concurrent transfer queuing, and cancellation.

### Phase 4: JSON-RPC Service & Lifecycle (`droidbridge`)
- [ ] TDD: Write unit tests for HTTP `Host`/`Origin`/token guard, constant-time token check, JSON-RPC schema validation, error codes, `options.json` persistence, and `rpc.json` atomic lifecycle.
- [ ] Implement Axum server, all `db.*` RPC methods, transfer manager actor, `rpc.json` write/cleanup, `SIGINT`/`SIGTERM` graceful shutdown, and CLI entrypoints (`serve`, `--uninstall`, `--version`, UI exec).
- [ ] End-to-end RPC integration tests (startup, auth rejection, device/storage/fs/transfer calls via loopback HTTP, shutdown cleanup).

### Phase 5: macOS Desktop UI (`droidbridge-window`)
- [ ] Implement `client.rs` (daemon discovery/spawning via `rpc.json`/`host.json`), `look.rs` (`look.json` + macOS theme), `launch.rs` (`--theme`, `--lang`, `--settings`, `--device`).
- [ ] Implement responsive macOS UI: device sidebar, status/unlock banners, storage tabs, breadcrumb bar, sortable file table with context menu, upload/download file pickers, transfer queue panel with speed/progress/cancel, settings view, and empty/loading/error/disconnected states.
- [ ] Verify `cargo test` and build `DroidBridge.app` bundle locally.

### Phase 6: RustyFiles Host Integration
- [ ] Implement macOS host adapter in `/tmp/ref-repos/rustyfiles` (clean branch): `DroidBridge.swift`, `DroidBridgePage.swift` (or integrated `FileListController` view), `Sidebar.swift` device entries, `BrowserWindowController.swift` `rustyfiles:droidbridge/...` navigation, `StatusCenter` cards.
- [ ] Test building `rustyfiles` macOS app (`macos/build.sh`), install DroidBridge via local `RF_ADDONS_MANIFEST` in Settings → Add-ons, and verify Open + add-on launch + non-regression of Ferry & HyperDownload.

### Phase 7: Release Workflow & Packaging
- [ ] Create `.github/workflows/release.yml` building `droidbridge-<version>-macos-arm64.zip` and `droidbridge-<version>-macos-x64.zip` + `.sha256` on `v*` tags, bundling `DroidBridge.app`, `LICENSE`, `README.md`, `PRIVACY.md`, and notices.
- [ ] Create local packaging & verification script (`scripts/package-macos.sh`) and document Developer ID signing & `notarytool` notarization requirements.

### Phase 8: Marketplace Entry Preparation
- [ ] Prepare validated `addons.json` entry template and verification script (`scripts/verify-addons-entry.py`), populating exact release URLs/sizes/checksums ONLY if/when real release artifacts are published.

### Phase 9: Hardware Testing & Verification Gate
- [ ] Check for attached real Android hardware; run all automated unit + integration tests; run live smoke checks on service + UI + RustyFiles host; produce honest hardware verification report distinguishing what was executed on real hardware vs virtual device vs CI.
