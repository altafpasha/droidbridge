# Troubleshooting

## Phone Not Appearing in Devices List

1. **Check USB mode on the Android phone**:
   - Unlock the phone screen.
   - Swipe down the notification shade, tap the **USB** notification, and choose **File Transfer / Android Auto** (MTP).
   - Modes such as **Charging only / No data transfer**, **MIDI** (`class=0x01`), or **USB Tethering** do not expose an MTP interface, so DroidBridge intentionally shows no storage until File Transfer (MTP) is selected.
2. **Try a different USB cable or port**:
   - Charge-only cables omit USB data lines. Confirm the device enumerates on USB (`ioreg -p IOUSB -w0`).
3. **Click Scan / Refresh** inside DroidBridge or RustyFiles after switching USB mode.

## "USB Busy" or Exclusive Access Error (`ExclusiveAccess`)

macOS allows only one user-space process to claim an MTP USB interface at a time.

- Close apps that automatically claim Android MTP/PTP devices: **Photos**, **Image Capture**, **Android File Transfer**, **OpenMTP**, or **MacDroid** (`ptpcamerad`).
- Ensure two separate `droidbridge serve` daemons are not running with different `--data` paths (`ps aux | grep droidbridge`). When installed as a RustyFiles add-on, `DroidBridge.swift` writes `host.json` next to the binary so standalone `DroidBridge.app` shares RustyFiles' running daemon cleanly.
- If another daemon was left running from an old path, quit both apps or stop stale `droidbridge` processes and click **Retry**.

## "Phone Storage Locked or Unavailable" (`LockedOrNoStorage`)

MTP opened a session, but Android returned zero `StorageInfo` volumes:
- Unlock the phone screen (PIN/biometric) and confirm any "Allow access to phone data?" prompt.

## Transfer Interrupted or Cable Unplugged (`Disconnected` / `DeviceReset`)

- Cancel or unplugging marks in-flight transfers as `cancelled` or `failed` and removes incomplete `.dbpart` temporary files on macOS.
- Reconnect the USB cable, unlock the phone, re-select **File Transfer**, and click **Retry** / **Scan**.

## RustyFiles Shows Old Third-Party `MacDroid` Cloud Folders

If you previously installed **MacDroid**, macOS may still hold `MacDroid-*` directories under `~/Library/CloudStorage/`. Right-click them in the RustyFiles sidebar and select **Hide this place**, or remove them from Finder (`⌘⇧G` → `~/Library/CloudStorage/`) and quit any MacDroid Finder/FileProvider components.
