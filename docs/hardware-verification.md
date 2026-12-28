# Hardware Verification Report & Checklist

## Current Hardware Status

Real physical Android USB MTP verification was executed on **2026-12-28** using a **OnePlus 13R** (`vid=0x18d1`, `pid=0x4ee8`, serial `78bb1215`) on **macOS arm64** via `scripts/hardware-smoke-test.py`:

- **Before MTP enabled (USB MIDI mode, `class=0x01`)**: `db.refreshDevices` returned `[]` cleanly without crashing or exposing non-MTP MIDI endpoints as storage.
- **In File Transfer (MTP) mode**:
  - `db.refreshDevices` discovered `OnePlus 13R` (`78bb1215`, `state=available`).
  - `db.connect` exposed `Internal shared storage` (`00010001`, total `235423690752` B, free `16622522368` B).
  - `db.list` enumerated `88` root entries in `00010001`.
  - `db.createDirectory`, small (`128 KiB`) upload/download with SHA-256 verification, `conflict_policy: "rename"` creating `small (1).bin`, `64 MiB` streaming upload (`31.2 MiB/s`, peak reported `37881077 B/s`) and download (`25.7 MiB/s`, peak reported `38497406 B/s`) with exact SHA-256 match, mid-transfer `db.cancelTransfer` with partial file cleanup, `db.rename`, `db.stat`, and `db.delete` cleanup all **passed**.

### Remaining Hardware Items Not Tested

- **Physical cable pull mid-transfer**: not triggered during automated script run (disconnect recovery is covered in `db-mtp-engine/tests/virtual_mtp.rs`, not yet by a live physical unplug).
- **Removable microSD secondary storage**: OnePlus 13R only exposes Internal shared storage (`00010001`), so dual-volume hardware enumeration remains untested on an SD-equipped device.
- **Locked screen / Charge-only state transitions & ExclusiveAccess contention**: tested for non-MTP MIDI mode, while locked-device/another-MTP-app contention behavior relies on unit + error-classification tests unless triggered interactively.

## Automated Pre-Hardware Verification (Executed)

- `db-mtp-engine` unit tests (`cargo test -p db-mtp-engine --test unit_core --offline`): validates canonical virtual path parsing/normalization, parent-escape rejection, reserved filename checks, conflict resolution policies (`Rename`, `Overwrite`, `Skip`), cancellation token behavior, and transfer state transitions.
- `db-mtp-engine` virtual MTP tests (`cargo test -p db-mtp-engine --test virtual_mtp --offline`): opens a real `mtp-rs` MTP session against an in-memory `VirtualDevice`, creates nested directories, uploads and downloads files, tests >10 MiB streaming (`streaming_roundtrip_over_10_mib`), tests rename/delete, and tests mid-transfer cancellation (`cancel_token`).
- `droidbridge` RPC service tests (`cargo test -p droidbridge --offline`): verifies `Host`/`Origin` CSRF guard, constant-time bearer auth, atomic `rpc.json` creation & cleanup, `options.json` validation & persistence, and end-to-end JSON-RPC 2.0 session + transfer tracking over loopback TCP with a virtual MTP device.

## Physical Android Hardware Test Checklist

Run with a real Android device connected via USB cable (`File Transfer / Android Auto` MTP mode enabled after unlocking the screen):

1. **USB Discovery & Unlock/Mode Transitions**
   - Plug phone in while locked / charging-only (`No data transfer`).
   - Run `droidbridge serve --data /tmp/db-hw --downloads ~/Downloads` or launch `DroidBridge.app`.
   - Confirm `db.listDevices` reports the USB device with `state = "locked_or_no_storage"` or `"pending_mtp"` and clear user guidance rather than crashing.
   - Unlock phone and switch USB mode to **File Transfer (MTP)**; confirm `db.refreshDevices` / hotplug transitions device state to `"available"` and exposes storages without restarting the daemon.

2. **Exclusive USB Interface Handling**
   - If another macOS MTP app (e.g., Android File Transfer, OpenMTP, Preview, Image Capture) holds the USB interface exclusively, confirm DroidBridge reports an actionable `ExclusiveAccess` message naming conflicting MTP apps.
   - Close the conflicting app and retry `db.connect`; confirm immediate recovery.

3. **Multi-Storage & Browsing**
   - Verify **Internal shared storage** appears with accurate capacity/free space.
   - On a device with a removable microSD card (if present), verify the second storage volume appears independently (`db.listStorages`) with distinct `storage_key`s.
   - Browse `/DCIM/Camera`, `/Download`, and deep nested folders; verify modification timestamps, file sizes, and breadcrumbs.

4. **File Operations (CRUD)**
   - Create folder via `db.createDirectory` / UI **New Folder**.
   - Upload small (< 100 KB) and large (> 100 MB, e.g., video/ISO) files via UI drag-and-drop and Upload picker; verify SHA-256 matches original after re-download and RAM usage remains flat during streaming.
   - Download files to macOS `~/Downloads`; verify SHA-256 matches original.
   - Verify conflict policies (`rename`, `overwrite`, `skip`) when uploading/downloading duplicate names.
   - Rename file and empty/non-empty folder (`db.rename`).
   - Delete test file and folder (`db.delete`).

5. **Transfer Cancellation & USB Disconnect Recovery**
   - Start a large (> 200 MB) upload or download and click **Cancel** mid-transfer; verify transfer transitions cleanly to `"cancelled"` without leaving hung MTP sessions.
   - Start a large download or upload and physically unplug the USB cable mid-transfer; verify active transfer transitions cleanly to `"failed"` (`DeviceDisconnected`), `db.listDevices` updates after unplug, and re-plugging the USB cable allows connecting cleanly again without restarting `droidbridge`.

6. **RustyFiles Host End-to-End**
   - Install `droidbridge-<version>-macos-arm64.zip` inside RustyFiles (**Settings → Add-ons**).
   - Connect Android phone; verify it appears in the RustyFiles sidebar, opens inside a RustyFiles tab with breadcrumbs, and reports uploads/downloads in RustyFiles' **Status Center**.

## Test Log

| Date | Mac Arch / macOS | Android Device / OS | Test Items Passed | Notes / Anomalies |
| :--- | :--- | :--- | :--- | :--- |
| 2026-12-28 | arm64 / Darwin 27.3 | OnePlus 13R (`78bb1215`) | Discovery, connect, storage `00010001`, 88-entry list, mkdir, rename/stat, delete, small & 64 MiB SHA-256 transfers, rename conflict policy, cancel cleanup | Found & fixed stale `TransferRecord.remote_path`/`local_path` under `ConflictPolicy::Rename` during hardware run. Physical mid-transfer cable unplug & removable microSD not tested. |
