# DroidBridge

Manage Android phone files directly from your Mac over USB using MTP. Built as an independently installable add-on for [RustyFiles](https://github.com/gelenmedya/rustyfiles).

## Workspace Crates

- `crates/db-mtp-engine`: Pure-Rust USB MTP engine over `mtp-rs` (`nusb`), device discovery, session management, canonical virtual paths, directory operations, and streaming transfers.
- `crates/droidbridge`: Background service (`droidbridge serve`), authenticated loopback JSON-RPC 2.0 server, `rpc.json` lifecycle, persistent `options.json`, and CLI launcher.
- `crates/droidbridge-window`: Standalone macOS desktop UI (`droidbridge-window`) for browsing Android storages, uploading/downloading files, and managing transfer queues.

## Usage

Run the standalone window (which starts `droidbridge serve` automatically if not already running):

```sh
cargo run -p droidbridge-window
```

Or run the headless service directly:

```sh
cargo run -p droidbridge -- serve --data ~/Library/Application\ Support/DroidBridge
```

## Notes on macOS MTP Access

- Unlock your Android phone and select **File Transfer / MTP** in the USB preferences notification.
- If macOS `ptpcamerad` / Photos / Image Capture / Android File Transfer already holds exclusive USB access to the phone, close those apps or reconnect the USB cable.

## License

MIT. See [LICENSE](LICENSE). Uses `mtp-rs` (MIT OR Apache-2.0).
