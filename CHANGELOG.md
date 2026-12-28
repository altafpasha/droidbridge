# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.1] - 2026-12-28

### Added
- **Cross-transport Copy / Cut / Paste (`db-mtp-engine`, `droidbridge`, `droidbridge-window`)**: Right-click Finder-style context menus, keyboard shortcuts (`Cmd+C`, `Cmd+X`, `Cmd+V`, `Cmd+A`, `Delete`, `Enter`), drag-and-drop, recursive folder/empty-folder transfers (`db.paste`, `db.probeConflicts`, `db.retryTransfer`), filename conflict prompts (`Replace`, `Keep Both`, `Skip`, `Cancel`), `Get Info`, and safe post-verification `Cut` deletion across Mac ↔ Android and same-device MTP folders.
- **macOS DMG Installer (`scripts/create-dmg.sh`)**: Reproducible compressed `UDZO` disk images (`DroidBridge-arm64.dmg`, `DroidBridge-x86_64.dmg`) with Finder background artwork, `/Applications` shortcut, first-launch security guide, and `SHA256SUMS`.
- **RustyFiles Community Add-on Package (`addon/`)**: Self-contained marketplace manifest (`addon/addons.json`), host Swift sources (`addon/rustyfiles-host/`), clean upstream host patch (`addon/rustyfiles-macos-host-adapter.patch`), and submission guide (`addon/README.md`).
- **Branding, Open-Source Docs & CI**: USB Glow icon set (`assets/branding/`), `AppIcon.icns` generator (`scripts/make_icon.swift`), `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `ROADMAP.md`, `SUPPORT.md`, `docs/` guides, `.github/workflows/ci.yml`, and hardened tag-based `.github/workflows/release.yml` validations.

## [0.1.0] - 2026-12-28 (Pre-release / Local Build)

### Added
- **`db-mtp-engine`**: Rust USB MTP engine built over `mtp-rs` (`v0.43.1`), featuring device discovery, hotplug watching, unlock/USB-mode detection, `ExclusiveAccess` error handling, canonical virtual paths, directory CRUD, streaming uploads/downloads, cancellation, and `StaleHandle` / disconnect recovery.
- **`droidbridge`**: Headless loopback JSON-RPC 2.0 daemon (`serve`), `Host`/`Origin` CSRF middleware, 256-bit constant-time bearer auth, `0600` atomic `rpc.json` lifecycle, `options.json` persistence, and `.app` wrapper entrypoint.
- **`droidbridge-window`**: Standalone GPUI + `rf-ui` macOS UI with `font-kit` CoreText rendering, RustyFiles-aligned dark/light frosted glass design (`WindowBackgroundAppearance::Blurred`), device/storage navigation, breadcrumbs, drag-and-drop uploads, transfer queue, settings, and `host.json` daemon sharing.
- **RustyFiles macOS host adapter**: Patch and integration docs (`docs/rustyfiles-macos-host-adapter.patch`) wiring connected Android devices into the RustyFiles sidebar, tab browser, omnibar breadcrumbs, and Status Center.
- **Packaging & verification scripts**: `scripts/package-macos.sh` (`macos-arm64` & `macos-x64` zip + SHA-256), `scripts/verify-addons-entry.py`, and `scripts/hardware-smoke-test.py` (verified against a physical OnePlus 13R).
