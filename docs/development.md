# Development Guide

## Prerequisites

- **macOS** (Apple Silicon or Intel) with Xcode / Xcode Command Line Tools (`swift`, `codesign`, `ditto`). Note: `droidbridge-window` enables `gpui_platform`'s `runtime_shaders` feature so builds do **not** require downloading Apple's optional Metal Toolchain package.
- **Rust toolchain** `>= 1.90` (`rustup target add aarch64-apple-darwin x86_64-apple-darwin` for cross-compilation).
- **Python 3** for validation and hardware smoke-test scripts.

## Building & Running

```sh
# Format check & lint
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# Run unit & virtual-device MTP tests (engine + UI)
cargo test -p db-mtp-engine -p droidbridge-window --locked

# Run daemon RPC & auth integration tests (requires loopback socket access)
cargo test -p droidbridge --locked

# Run the standalone macOS desktop UI (auto-spawns `droidbridge serve`)
cargo run -p droidbridge-window

# Or start only the background RPC daemon
cargo run -p droidbridge -- serve --data /tmp/db-dev --downloads ~/Downloads
```

## Building macOS Release Archives

```sh
./scripts/package-macos.sh aarch64-apple-darwin macos-arm64 dist
./scripts/package-macos.sh x86_64-apple-darwin macos-x64 dist
python3 scripts/verify-addons-entry.py docs/addons-entry.json --dist-dir dist
```

Re-render brand PNGs from `scripts/make_icon.swift` when updating `assets/branding/icon-source.png`:

```sh
swift scripts/make_icon.swift --png assets/branding/icon-source.png assets/branding/icon.png 256
cp assets/branding/icon.png assets/droidbridge-256.png
```

## Testing With Physical Android Hardware

Connect an unlocked Android phone over USB set to **File Transfer / Android Auto (MTP)** and run:

```sh
python3 scripts/hardware-smoke-test.py
```

The script starts a temporary `droidbridge serve`, discovers the phone, enumerates storages, verifies CRUD + 128 KiB and 64 MiB SHA-256 transfers + rename conflicts + mid-transfer cancellation inside a temporary folder on the phone, and removes the temporary folder when done.

## Testing With RustyFiles Locally

1. Clone `gelenmedya/rustyfiles` and apply [docs/rustyfiles-macos-host-adapter.patch](rustyfiles-macos-host-adapter.patch).
2. Build with `./macos/build.sh release`.
3. Create a local manifest via `dist/addons-local.json` (with `file://` archive URLs + matching SHA-256/size) and launch RustyFiles with:
   ```sh
   open -n --env RF_NOFERRY=1 --env RF_ADDONS_MANIFEST=/path/to/addons-local.json /path/to/rustyfiles.app
   ```
4. Run RustyFiles' macOS regression suite including DroidBridge host checks:
   ```sh
   env RF_NOFERRY=1 RF_SELFTEST=1 RF_ADDONS_MANIFEST=/path/to/addons-local.json /path/to/rustyfiles.app/Contents/MacOS/RustyFiles
   ```
