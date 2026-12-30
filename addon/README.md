# DroidBridge — RustyFiles Add-on Package & Marketplace Guide

This folder contains everything needed to inspect, test, package, and submit **DroidBridge** as a [RustyFiles](https://github.com/gelenmedya/rustyfiles) community add-on.

## Contents

| Path | Purpose |
| :--- | :--- |
| [addons.json](addons.json) | Community-ready manifest (`RF_ADDONS_MANIFEST` compatible + template for `gelenmedya/rustyfiles/addons.json`) |
| [rustyfiles-host/DroidBridge.swift](rustyfiles-host/DroidBridge.swift) | Swift loopback JSON-RPC client, pasteboard bridge (`NSPasteboard`), device monitor, and Status Center transfer runner |
| [rustyfiles-host/DroidBridgePage.swift](rustyfiles-host/DroidBridgePage.swift) | Native AppKit Android storage browser view (right-click Copy/Cut/Paste, New Folder, Rename, Delete, Get Info, drag-and-drop) |
| [rustyfiles-macos-host-adapter.patch](rustyfiles-macos-host-adapter.patch) | Full patch against upstream `gelenmedya/rustyfiles` wiring sidebar items, `AddonsPage`, `FileListController`, and `BrowserWindowController` |

---

## 1. How Others Can Install the Add-on Right Now

### Option A: Using Your Own Add-on Feed (`RF_ADDONS_MANIFEST`) — No Upstream Merge Required

Any macOS RustyFiles user can test or install DroidBridge straight from **Settings → Add-ons** by pointing `RF_ADDONS_MANIFEST` at your manifest (once committed to `main`):

```sh
RF_ADDONS_MANIFEST="https://raw.githubusercontent.com/altafpasha/droidbridge/main/addon/addons.json" \
  open -n /Applications/rustyfiles.app
```

1. Open **RustyFiles → Settings → Add-ons**.
2. Click **Install** next to **DroidBridge** (RustyFiles downloads the macOS archive matching the user's CPU, verifies SHA-256, and unpacks into `~/Library/Application Support/rustyfiles/addons/droidbridge/<version>/`).
3. Click **Open** to launch DroidBridge (`DroidBridge.app` automatically inherits RustyFiles' theme/language via `look.json`).

> **Note:** DroidBridge is an experimental macOS community add-on that provides Android USB MTP file browsing and transfers through the standalone DroidBridge application. RustyFiles can install and launch the standalone application. Native in-tab browsing inside RustyFiles is not currently available in the unpatched upstream application (it is proposed separately in [rustyfiles-macos-host-adapter.patch](rustyfiles-macos-host-adapter.patch)).

### Preferences & Temporary Runtime State

- **Standalone application**: `~/Library/Application Support/DroidBridge`
- **RustyFiles-hosted application** (installed under `~/Library/Application Support/rustyfiles/addons/droidbridge/`): `~/Library/Application Support/rustyfiles/droidbridge`

Both locations store `options.json` and `window.json`, along with `rpc.json` as temporary runtime state that is cleaned up during normal shutdown (`db.shutdown`, `SIGINT`, or `SIGTERM`).

### Option B: Standalone Mac Installer (`.dmg`)

For users who do not need RustyFiles Add-ons Store installation yet, link them to `DroidBridge-arm64.dmg` or `DroidBridge-x86_64.dmg` on [GitHub Releases](https://github.com/altafpasha/droidbridge/releases).

---

## 2. How to Publish to the Official RustyFiles Community Add-ons Store

Upstream `gelenmedya/rustyfiles` enforces strict rules in [`docs/addons.md`](https://github.com/gelenmedya/rustyfiles/blob/main/docs/addons.md):

1. **Tag a Clean CI-Built Release (`github-actions[bot]`)**:
   - Upstream rule #2 requires that `.zip` files listed in `addons.json` are **built and attached automatically by `.github/workflows/release.yml` from a `vX.Y.Z` tag (`github-actions[bot]`)**, never uploaded manually.
   - Commit and push your latest code to `main`, create the next version tag (for example `v0.1.1` matching `Cargo.toml`), and wait for `.github/workflows/release.yml` (`macos-15-intel`) to publish the `.zip` assets cleanly.
2. **Verify Exact Hashes & Metadata**:
   - Download/inspect the CI-generated `.zip` SHA-256 and byte sizes.
   - Update `version`, `url`, `sha256`, and `size` in `addon/addons.json` and validate locally:
     ```sh
     python3 scripts/verify-addons-entry.py addon/addons.json
     ```
   - Ensure community fields (`"by": "community"`, `"author": "altafpasha"`, `"experimental": true`, `"uninstall": "--uninstall"`, `"screenshots": [...]`, `"icon"`) are present and remove `"_note"`.
3. **Open a Pull Request on `gelenmedya/rustyfiles`**:
   - Fork `https://github.com/gelenmedya/rustyfiles`.
   - Append the `droidbridge` object from [addons.json](addons.json) to the end of `addons.json` at the root of `gelenmedya/rustyfiles`.
   - Test upstream validation inside your `rustyfiles` fork before submitting:
     ```sh
     cargo test -p rf-app --lib addons_page
     ```
   - Open a PR titled **`DroidBridge joins the add-on list`** linking:
     - Your GitHub Actions tag release run URL
     - `--uninstall` behavior (`droidbridge --uninstall` exits cleanly with no LaunchAgents/system changes outside its folder) and preferences/runtime-state paths (`~/Library/Application Support/rustyfiles/droidbridge` when hosted by RustyFiles; `~/Library/Application Support/DroidBridge` standalone; `rpc.json` is temporary runtime state cleaned up on normal shutdown)
     - Network behavior (`100%` local USB + `127.0.0.1` loopback RPC only)
     - Tested macOS architectures & real Android device hardware verification + screenshot.
4. **Separate Host UI Integration PR**:
   - Native sidebar browsing and in-tab Status Center transfers are not part of the marketplace listing PR or unpatched upstream RustyFiles; they live separately in [rustyfiles-macos-host-adapter.patch](rustyfiles-macos-host-adapter.patch).
