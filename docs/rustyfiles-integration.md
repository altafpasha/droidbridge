# RustyFiles macOS Host Integration (Separate Proposal)

> **Status:** Native in-tab browsing and sidebar integration inside RustyFiles are **not** currently available in the unpatched upstream `gelenmedya/rustyfiles` Mac application. Unpatched RustyFiles installs DroidBridge from **Settings → Add-ons** and launches the standalone `DroidBridge.app` window via **Open**. The changes documented below belong to a separate host integration PR (`PR #7290` / `docs/rustyfiles-macos-host-adapter.patch`).

## Architecture Overview

RustyFiles' macOS app (`macos/Sources/RustyFiles/` + `crates/rf-mac`) uses a Swift/AppKit frontend backed by UniFFI bindings to `rf-core`, `rf-archive`, and `rf-nearby`. Add-ons follow the same external process + loopback JSON-RPC model as `HyperDownload`:

1. **Installation & Discovery (`Addons.swift`, `AddonsPage.swift`)**
   - RustyFiles installs archives matching the `macos-arm64` / `macos-x64` keys inside `addons.json`.
   - `Addons.install(_:from:)` extracts `DroidBridge.app` via `ditto`, locates `DroidBridge.app/Contents/MacOS/droidbridge`, records `installed.json`, and invokes `DroidBridge.startMonitor()`.
   - Because `droidbridge` lives inside `DroidBridge.app/Contents/MacOS/droidbridge`, `Addons.app("droidbridge")` resolves the `.app` bundle and enables the **Open** action in **Settings → Add-ons**, which launches the standalone GPUI window via `droidbridge-window` with `--theme`, `--lang`, and `RUSTYFILES_LOOK`.
   - Uninstalling triggers `DroidBridge.stopMonitor()` cleanly before removing the add-on directory.

2. **Daemon Lifecycle & Loopback RPC Client (`DroidBridge.swift`)**
   - `DroidBridge.ensureDaemon()` spawns the installed `droidbridge` binary with:
     `serve --data <Application Support>/rustyfiles/droidbridge --downloads <~/Downloads>`
   - Reads and caches `rpc.json` (`port` + bearer `token`) and enforces local authentication on `http://127.0.0.1:<port>/rpc`.
   - Polls `db.listDevices` on a background monitor while running and posts `.rfDroidBridgeChanged` whenever connected USB MTP phones appear, disappear, or change state.
   - `AppDelegate` starts the monitor on launch when `DroidBridge.isInstalled` (unless `RF_SELFTEST` is set) and calls `DroidBridge.shutdownIfRunning()` in `applicationWillTerminate`.

3. **Sidebar & Browser Integration (`Sidebar.swift`, `BrowserWindowController.swift`, `FileListController.swift`, `DroidBridgePage.swift`)**
   - `SidebarView.Kind.droidbridge` renders connected Android phones directly in the sidebar above `HyperDownload` / `Trash` using the `"usb"` icon.
   - Clicking a device opens a RustyFiles tab addressed as `rustyfiles:droidbridge?device=<id>[&path=<remote_path>]`.
   - `BrowserTab.droidBridgeTarget` integrates with RustyFiles' native tab bar (`TabInfo`), omnibar breadcrumbs, back/forward history, refresh, and Up navigation.
   - `FileListController.showDroidBridge(_:)` embeds `DroidBridgePageView`, supporting storage volume switching, folder browsing, folder creation, file rename/delete, drag-and-drop or picker uploads, double-click/menu downloads, and **Status Center** transfer cards (`DroidBridge.download` / `DroidBridge.upload`) with real-time byte progress and cancellation via `db.cancelTransfer`.

## Patch Artifact

The complete host-side diff developed against `gelenmedya/rustyfiles` (branch `droidbridge-host`) is archived at `docs/rustyfiles-macos-host-adapter.patch` for upstream submission.

> **Verification scope:** Compilation and local end-to-end host execution without breaking Ferry or HyperDownload are tested against the built `macos/build/rustyfiles.app`; live phone browsing inside the sidebar requires physical Android USB hardware (see `docs/hardware-verification.md`).
