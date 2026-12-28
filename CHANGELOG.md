# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Original geometric branding suite (`assets/branding/`), updated `AppIcon.icns` generator (`scripts/make_icon.swift`), `brand-guide.md`, and cropped live RustyFiles preview image.
- Complete open-source documentation (`CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `ROADMAP.md`, `SUPPORT.md`) and `docs/` guides.
- GitHub Actions CI workflow (`.github/workflows/ci.yml`), issue/PR templates, `.editorconfig`, and `.gitattributes`.

## [0.1.0] - 2026-12-28 (Pre-release / Local Build)

### Added
- **`db-mtp-engine`**: Rust USB MTP engine built over `mtp-rs` (`v0.43.1`), featuring device discovery, hotplug watching, unlock/USB-mode detection, `ExclusiveAccess` error handling, canonical virtual paths, directory CRUD, streaming uploads/downloads, cancellation, and `StaleHandle` / disconnect recovery.
- **`droidbridge`**: Headless loopback JSON-RPC 2.0 daemon (`serve`), `Host`/`Origin` CSRF middleware, 256-bit constant-time bearer auth, `0600` atomic `rpc.json` lifecycle, `options.json` persistence, and `.app` wrapper entrypoint.
- **`droidbridge-window`**: Standalone GPUI + `rf-ui` macOS UI with `font-kit` CoreText rendering, RustyFiles-aligned dark/light frosted glass design (`WindowBackgroundAppearance::Blurred`), device/storage navigation, breadcrumbs, drag-and-drop uploads, transfer queue, settings, and `host.json` daemon sharing.
- **RustyFiles macOS host adapter**: Patch and integration docs (`docs/rustyfiles-macos-host-adapter.patch`) wiring connected Android devices into the RustyFiles sidebar, tab browser, omnibar breadcrumbs, and Status Center.
- **Packaging & verification scripts**: `scripts/package-macos.sh` (`macos-arm64` & `macos-x64` zip + SHA-256), `scripts/verify-addons-entry.py`, and `scripts/hardware-smoke-test.py` (verified against a physical OnePlus 13R).
