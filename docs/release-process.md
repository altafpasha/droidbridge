# Release Process & Readiness

## Pre-Release Consistency Checklist

1. Confirm workspace version in [Cargo.toml](../Cargo.toml) (`[workspace.package].version`) matches:
   - [addon/addons.json](../addon/addons.json) and [docs/addons-entry.json](addons-entry.json) (`version` and download URLs)
   - [CHANGELOG.md](../CHANGELOG.md) top release heading
   - Git tag format `v<version>` (e.g., `v0.1.1`)
2. Verify [assets/Info.plist](../assets/Info.plist) keeps `__VERSION__` placeholder intact (substituted by `scripts/package-macos.sh`) and `CFBundleIconFile` resolves `AppIcon.icns`.
3. Run full local checks and build both architectures cleanly:
   ```sh
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo test --workspace --locked
   ./scripts/package-macos.sh aarch64-apple-darwin macos-arm64 dist
   ./scripts/package-macos.sh x86_64-apple-darwin macos-x64 dist
   python3 scripts/check-docs.py
   python3 scripts/verify-addons-entry.py docs/addons-entry.json --dist-dir dist
   ```
4. Confirm Apple Developer ID signing and notarization secrets are configured on GitHub Actions if shipping signed/notarized public builds (see [code-signing-and-notarization.md](code-signing-and-notarization.md)).

## Reproducible DMG & Archive Outputs

`scripts/package-macos.sh` builds both binaries, generates `AppIcon.icns`, signs `DroidBridge.app`, zips the RustyFiles archive (`droidbridge-<version>-macos-<arch>.zip`), invokes `scripts/create-dmg.sh` (which renders `.background/background.png` via `scripts/make_dmg_bg.swift` and assembles a verified compressed `UDZO` DMG with `/Applications` symlink and `Install & First-Launch.txt`), and writes `dist/SHA256SUMS`:

- `dist/DroidBridge-arm64.dmg`
- `dist/DroidBridge-x86_64.dmg`
- `dist/droidbridge-<version>-macos-arm64.zip` (+ `.sha256`)
- `dist/droidbridge-<version>-macos-x64.zip` (+ `.sha256`)
- `dist/SHA256SUMS`

## Automated GitHub Release Workflow (`.github/workflows/release.yml`)

Triggered on pushing a `v*` tag:

- Matrix builds `aarch64-apple-darwin` (`macos-arm64`) and `x86_64-apple-darwin` (`macos-x64`) on `macos-15-intel`.
- Runs `cargo fmt --all -- --check`, `cargo clippy`, `cargo test --locked`, `scripts/check-docs.py`, and `scripts/verify-addons-entry.py`.
- Imports Apple Developer ID `.p12` certificate and stores `notarytool` credentials when repository secrets exist (falls back cleanly to ad-hoc signing otherwise).
- Uploads `DroidBridge-arm64.dmg`, `DroidBridge-x86_64.dmg`, `droidbridge-<version>-macos-*.zip`, `.sha256` sidecars, and `SHA256SUMS` to the GitHub Release for `v<version>`.

> Note: Do **not** update upstream `gelenmedya/rustyfiles` `addons.json` with remote SHA-256 values until inspecting the final published GitHub release assets, because signing/notarization changes byte sizes and SHA-256 digests.
