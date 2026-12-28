# Privacy Policy — DroidBridge

DroidBridge operates entirely locally on your Mac and over your direct USB connection to your Android device.

## Data collection and network access

- **No telemetry, analytics, or crash uploads.** DroidBridge does not contact external servers, cloud services, or analytics providers.
- **Loopback-only local RPC.** The background service (`droidbridge serve`) binds strictly to `127.0.0.1` on an ephemeral local port, authenticates every request with a randomly generated 256-bit token stored in `rpc.json` inside your user application support directory, and rejects cross-origin browser requests.
- **Local storage.** Preferences (`options.json`), window layout (`window.json`), and service discovery (`rpc.json`) are stored locally on your Mac. No file contents, device serials, or filenames leave your machine.

## File operations

- Files transferred between your Mac and your Android device move directly between local disk and USB MTP using streaming buffers.
- DroidBridge does not inspect, index, or upload file contents.
