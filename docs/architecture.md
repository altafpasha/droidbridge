# Architecture

DroidBridge separates USB MTP protocol handling, authenticated background serving, and desktop presentation across three workspace crates plus a thin host adapter in RustyFiles:

```text
droidbridge/
├── Cargo.toml                        # Workspace (resolver 3, edition 2024, MSRV 1.90)
├── crates/
│   ├── db-mtp-engine/                # MTP sessions, USB hotplug, canonical paths, transfers
│   ├── droidbridge/                  # Daemon CLI, Axum loopback HTTP/JSON-RPC 2.0, rpc.json
│   └── droidbridge-window/           # GPUI + rf-ui desktop browser & settings UI
├── docs/                             # Architecture, security, integration & release docs
├── scripts/                          # macOS icon/bundle packaging & hardware smoke tests
└── .github/workflows/                # ci.yml and release.yml
```

## System Topology & Data Flow

```mermaid
flowchart TB
    Phone["Android Phone<br/>USB MTP (File Transfer)"]
    subgraph Engine["db-mtp-engine"]
        USB["nusb + mtp-rs Discovery &amp; Hotplug"]
        Session["Session Manager &amp; VirtualPath Cache"]
        Queue["Per-Device Transfer State Machine<br/>(256 KiB Streaming Buffers)"]
    end
    subgraph Daemon["droidbridge (serve)"]
        Guard["Axum Middleware Guard<br/>Host + Origin Check"]
        RPC["JSON-RPC 2.0 Router<br/>Constant-Time Token Auth"]
        Store["rpc.json (0600) &amp; options.json"]
    end
    subgraph Clients["Local Desktop Frontends"]
        Window["droidbridge-window<br/>GPUI + rf-ui + font-kit"]
        Host["RustyFiles macOS Host<br/>DroidBridge.swift · Sidebar · StatusCenter"]
    end

    Phone <-->|"USB Bulk / Control"| USB
    USB <--> Session
    Session <--> Queue
    Queue <-->|"Hub (Arc)"| RPC
    Daemon -->|"Atomic writes"| Store
    Guard --> RPC
    Window <-->|"127.0.0.1 /jsonrpc + host.json"| Guard
    Host <-->|"127.0.0.1 /jsonrpc + host.json"| Guard
```

## Component Breakdown

### 1. MTP Engine (`crates/db-mtp-engine`)

- **USB Discovery & Monitoring (`manager.rs`)**: Enumerates MTP interfaces via `mtp_rs::MtpDevice::list_devices()` and watches arrivals/departures through `watch_devices()` / `DeviceWatchBuilder`. Non-MTP USB functions (e.g., Charge-only or MIDI) are ignored safely.
- **Session & Disconnect Handling**:
  - Maps `mtp-rs` errors into explicit UI classes (`ErrorClass`): `LockedOrNoStorage`, `ExclusiveAccess`, `Disconnected`, `StaleHandle`, `DeviceReset`, `AlreadyExists`, `StorageFull`, `Cancelled`.
  - On unplug (`HotplugEvent::Left` or disconnect error), clears open session handles, marks the device `disconnected`, and triggers active transfer cancellation flags so callers do not hang.
- **Canonical Virtual Paths (`path.rs`)**:
  - Replaces volatile session-local MTP `ObjectHandle`s (`u32`) with stable `<storage_key>/<segment1>/<segment2>` identifiers (`00010001/DCIM/Camera`).
  - Rejects empty strings, `.` / `..`, NUL bytes, backslashes, control characters, and segments above 254 UTF-16 code units.
  - Maintains an in-session path-to-handle cache (`RwLock<HashMap<...>>`) and re-resolves on `StaleHandle`.
- **Transfer Engine (`transfer.rs`, `manager.rs`)**:
  - Streams reads/writes in `256 KiB` (`STREAM_CHUNK_BYTES`) chunks using partial staging files (`.<name>.dbpart.<tx_id>`) cleanly removed on error or `db.cancelTransfer`.
  - Updates `TransferRecord` resolved destinations on `ConflictPolicy::Rename` (`update_resolved_local`, `update_resolved_remote`) so clients see the actual saved filename.
  - Tracks live rate (`SpeedTracker`) and ETA; resets live rate to `0` on terminal `Completed` / `Cancelled` / `Failed`.

### 2. Background Service (`crates/droidbridge`)

- **Entrypoint (`main.rs`)**:
  - `droidbridge serve [--data <dir>] [--downloads <dir>]`: starts hotplug monitoring, binds `127.0.0.1:0`, writes `rpc.json`, and handles `SIGINT` / `SIGTERM` or `db.shutdown`.
  - `--version`, `--uninstall`, `--help`: utility subcommands expected by CLI & RustyFiles add-on lifecycle.
  - Default GUI invocation: `execv`s sibling `droidbridge-window` inside `DroidBridge.app/Contents/MacOS/`.
- **Local RPC & Auth (`rpc.rs`, `guard.rs`, `host.rs`, `options.rs`)**:
  - Writes atomic `0600` `rpc.json` (`port`, 64-hex `token`, `pid`, `version`) and deletes it only if `pid` matches on shutdown.
  - `POST /jsonrpc` accepts JSON-RPC 2.0 single/batch calls (`4 MiB` max control payload), verifies `params[0] == "token:<secret>"` in constant time (`constant_time_eq`), and dispatches `system.listMethods`, `db.getVersion`, `db.getState`, `db.getOptions`, `db.setOptions`, `db.shutdown`, `db.listDevices`, `db.getDevice`, `db.refreshDevices`, `db.connect`, `db.disconnect`, `db.listStorages`, `db.list`, `db.stat`, `db.createDirectory`, `db.rename`, `db.delete`, `db.upload`, `db.download`, `db.getTransfer`, `db.listTransfers`, `db.cancelTransfer`, `db.clearFinishedTransfers`.
  - Persists user settings (`default_download_dir`, `conflict_policy`, `preserve_timestamps`, `auto_connect`, `show_hidden_files`) atomically in `options.json`.

### 3. Standalone macOS UI (`crates/droidbridge-window`)

- **Daemon Discovery (`client.rs`)**: Uses `~/Library/Application Support/DroidBridge` when launched standalone, or `~/Library/Application Support/rustyfiles/droidbridge` when installed under `rustyfiles/addons/droidbridge/` (or when sibling `host.json` / an active `rpc.json` is present). `rpc.json` is temporary runtime state cleaned up on normal shutdown (`db.shutdown`, `SIGINT`, or `SIGTERM`), while `options.json` and `window.json` store user preferences and window geometry.
- **Appearance (`look.rs`, `app.rs`)**: Uses `gpui_platform` (`font-kit`, `image`, `runtime_shaders`), follows system Light/Dark/Black appearance and `RUSTYFILES_LOOK` (`look.json`), defaults to `WindowBackgroundAppearance::Blurred` frosted glass, and renders file rows inside an inset floating card matching RustyFiles macOS metrics.
- **Views (`view.rs`, `model.rs`, `launch.rs`)**: Supports `--theme`, `--lang`, `--settings`, `--device <id>`, keyboard shortcuts (`Cmd+F`, `Cmd+R`, `Esc`), file drag-and-drop upload, modal rename/delete/new-folder dialogs, and an expandable transfer queue drawer.

### 4. RustyFiles Host Integration (Separate Proposal)

Native sidebar and in-tab browsing inside RustyFiles are not currently available in the unpatched upstream RustyFiles application (which installs and launches standalone `DroidBridge.app`). The separate host adapter proposal is documented in [rustyfiles-integration.md](rustyfiles-integration.md) and captured as a self-contained host diff in [rustyfiles-macos-host-adapter.patch](rustyfiles-macos-host-adapter.patch).

### 5. Packaging & Distribution

`scripts/package-macos.sh` builds `droidbridge` and `droidbridge-window` for `aarch64-apple-darwin` or `x86_64-apple-darwin`, renders `AppIcon.icns` via `scripts/make_icon.swift`, assembles `DroidBridge.app`, signs (`Developer ID` + `notarytool` when configured, ad-hoc otherwise), zips `droidbridge-<version>-macos-<arch>.zip`, and writes `.sha256`.
