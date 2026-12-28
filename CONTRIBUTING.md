# Contributing to DroidBridge

Thank you for helping improve DroidBridge!

## Before Opening a Pull Request

1. Read [docs/architecture.md](docs/architecture.md) and [docs/development.md](docs/development.md) to understand the crate boundaries (`db-mtp-engine`, `droidbridge`, `droidbridge-window`) and the RustyFiles host adapter.
2. Keep engine, daemon, and UI concerns separated:
   - USB/MTP protocol state lives in `crates/db-mtp-engine`.
   - Local loopback HTTP/JSON-RPC, authentication, and persistence live in `crates/droidbridge`.
   - Desktop rendering and interaction live in `crates/droidbridge-window`.
3. Never commit volatile `ObjectHandle` persistence across sessions; use canonical virtual paths (`<storage_key>/<segments>`).
4. Never fabricate hardware test results or release checksums. Clearly separate `virtual-device` tests from real Android USB hardware runs.

## Quality Checks

Run these checks locally before submitting a PR:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
python3 scripts/verify-addons-entry.py docs/addons-entry.json
```

If you change macOS bundling or icons:

```sh
./scripts/package-macos.sh aarch64-apple-darwin macos-arm64 dist
python3 scripts/verify-addons-entry.py docs/addons-entry.json --dist-dir dist
```

## Reporting Bugs & Feature Requests

- Use the GitHub issue templates in `.github/ISSUE_TEMPLATE/`.
- For physical Android hardware bugs, include macOS version/architecture, phone model + Android version, USB mode selected, and whether conflicting apps (Photos, Image Capture, Android File Transfer, MacDroid) were running.
