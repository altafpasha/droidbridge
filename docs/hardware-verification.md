# Hardware Verification Report & Checklist

## Current Hardware Status

During development on this workstation, no physical Android USB device was attached:

- `adb devices -l`: empty device list.
- `system_profiler SPUSBDataType`: no Android MTP interface present.

**Honest scope statement:** Real physical Android USB MTP hardware has **not** yet been tested in this environment. All automated engine and service tests to date exercised real `mtp-rs` protocol/session/streaming code paths against `mtp-rs`'s built-in `virtual-device` backend (`db-mtp-engine/tests/virtual_mtp.rs` and `droidbridge/tests/rpc_service.rs`), plus pure unit tests (`db-mtp-engine/tests/unit_core.rs`) and host/packaging smoke checks.

Do **not** claim physical Android compatibility on a specific phone OEM or Android OS build until the checklist below has been executed and recorded against real hardware.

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

## Test Log Template (Fill Upon Hardware Run)

| Date | Mac Arch / macOS | Android Device / OS | Test Items Passed | Notes / Anomalies |
| :--- | :--- | :--- | :--- | :--- |
| _TBD_ | _arm64 / macOS 26_ | _e.g. Pixel 8 / Android 15_ | _1–6 pending hardware_ | _Awaiting physical USB phone_ |
