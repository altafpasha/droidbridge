# Release Process & Readiness

## Pre-Release Consistency Checklist

1. Confirm workspace version in [Cargo.toml](../Cargo.toml) (`[workspace.package].version`) matches:
   - [docs/addons-entry.json](addons-entry.json) (`version` and download URLs)
   - [CHANGELOG.md](../CHANGELOG.md) top release heading
   - Git tag format `v<version>` (e.g., `v0.1.0`)
2. Verify [assets/Info.plist](../assets/Info.plist) keeps `__VERSION__` placeholder intact (substituted by `scripts/package-macos.sh`) and `CFBundleIconFile` resolves `AppIcon.icns`.
3. Run full local checks before tagging:
   ```sh
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace --locked
   ./scripts/package-macos.sh aarch64-apple-darwin macos-arm64 dist
   ./scripts/package-macos.sh x86_64-apple-darwin macos-x64 dist
   python3 scripts/verify-addons-entry.py docs/addons-entry.json --dist-dir dist
   ```
4. Confirm Apple Developer ID signing and notarization secrets are configured on GitHub Actions if shipping signed/notarized public builds (see [code-signing-and-notarization.md](code-signing-and-notarization.md)).

## Automated GitHub Release Workflow (`.github/workflows/release.yml`)

Triggered on pushing a `v*` tag:

- Matrix builds `aarch64-apple-darwin` (`macos-arm64`) and `x86_64-apple-darwin` (`macos-x64`) on `macos-latest`.
- Runs `cargo fmt --all -- --check`, `cargo clippy`, and `cargo test --locked` on `macos-arm64`.
- Imports Apple Developer ID `.p12` certificate and stores `notarytool` credentials when repository secrets exist (falls back cleanly to ad-hoc signing otherwise).
- Produces `droidbridge-<version>-macos-arm64.zip`, `droidbridge-<version>-macos-x64.zip`, and their `.sha256` sidecar files.
- Publishes artifacts onto the GitHub Release for `v<version>`.

> Note: Do **not** tag, push, or update upstream `gelenmedya/rustyfiles` `addons.json` with remote SHA-256 values until inspecting the final CI-built (and signed/notarized, if enabled) GitHub release assets, because Developer ID signing and stapling change zip byte sizes and SHA-256 digests.

## GitHub Release Description Template

```markdown
## DroidBridge v<VERSION>

Native macOS Android USB MTP browser, RPC daemon, and [RustyFiles](https://github.com/gelenmedya/rustyfiles) add-on.

### Highlights
- **MTP Engine (`db-mtp-engine`)**: USB discovery, hotplug watching, canonical paths, CRUD, streaming transfers, and cancellation.
- **Background Service (`droidbridge`)**: Loopback JSON-RPC 2.0 daemon with `Host`/`Origin` CSRF guard and constant-time token auth.
- **macOS UI (`droidbridge-window`)**: Glassy light/dark GPUI browser with shared `host.json` daemon support.

### Downloads & Checksums
| Architecture | Archive | SHA-256 |
| :--- | :--- | :--- |
| Apple Silicon (`arm64`) | `droidbridge-<VERSION>-macos-arm64.zip` | See `.sha256` |
| Intel (`x64`) | `droidbridge-<VERSION>-macos-x64.zip` | See `.sha256` |

### Signing & Compatibility Notes
- **Signing status**: Signed & notarized if built with Apple Developer ID secrets; otherwise ad-hoc signed (`codesign --force --sign -`).
- **Hardware testing**: Tested on Apple Silicon macOS with a physical OnePlus 13R (`File Transfer / MTP`). Unlock your phone and select **File Transfer** when connecting over USB.
```
