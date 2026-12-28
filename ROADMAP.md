# Roadmap

This roadmap tracks verified capabilities vs upcoming milestones. Transport stability over USB comes before any wireless expansion.

## Phase 1 — USB MTP Foundation (`v0.1.0`, Implemented)

- [x] Three-crate Rust workspace (`db-mtp-engine`, `droidbridge`, `droidbridge-window`)
- [x] USB MTP discovery, session opening, storage enumeration, CRUD, streaming transfers, and cancellation
- [x] Loopback JSON-RPC 2.0 daemon with `Host`/`Origin` guard and constant-time token verification
- [x] Standalone GPUI macOS UI with CoreText (`font-kit`) and dark/light blurred glass themes
- [x] RustyFiles macOS Swift/AppKit host adapter (`droidbridge-host` patch) & shared `host.json` daemon discovery
- [x] Automated macOS packaging (`macos-arm64` & `macos-x64`) and local physical OnePlus 13R MTP verification

## Phase 2 — Hardware Hardening & Public Release (Next)

- [ ] Broaden physical Android device matrix (Samsung, Pixel/Android 14–16, removable microSD card devices, Intel `x86_64` Mac hardware run)
- [ ] Physical mid-transfer cable unplug soak testing and lock-screen / mode-switch transitions
- [ ] Configure Apple Developer ID signing and `notarytool` notarization secrets in GitHub Actions
- [ ] Publish tagged `v0.1.0` GitHub release and submit upstream PRs to `gelenmedya/rustyfiles` (`droidbridge-host` + `addons.json`)

## Phase 3 — Planned Future Enhancements (Post-USB Stability)

- [ ] File preview thumbnails and batch multi-file folder transfers (recursive directory upload/download)
- [ ] Optional Wi-Fi / LAN transfer transport (only after USB MTP reliability across OEMs is verified)
- [ ] Optional Windows/Linux host evaluation (currently out of scope; primary target is macOS)
