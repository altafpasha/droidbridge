# Security Model

DroidBridge exposes local file and USB MTP device operations only to trusted processes running under the same macOS user account.

## Trust Boundaries & Controls

| Surface | Threat Addressed | Implemented Control (`crates/droidbridge` &amp; `crates/db-mtp-engine`) |
| :--- | :--- | :--- |
| Network Listener | Remote LAN/WAN access | `droidbridge serve` binds strictly to `(127.0.0.1, 0)` in `main.rs`; `0.0.0.0` is never used. |
| Browser CSRF &amp; DNS Rebinding | Malicious webpages calling local RPC | `guard::check_request` requires a single `Host` equal to `127.0.0.1:<port>` or `localhost:<port>`, and rejects any request carrying a foreign or duplicate `Origin` header (`403 Forbidden`). |
| Local Multi-User / Unauth Callers | Unauthorized local JSON-RPC calls | `host::generate_token` creates 32 CSPRNG bytes (`getrandom::fill`, 64-char hex). `host::write_rpc_file` writes atomically with `0600` Unix permissions. `rpc::handle_one` requires `params[0] == "token:<secret>"` verified by `guard::constant_time_eq`. |
| Stale Port Reuse | Connecting to a dead or wrong PID | `host::remove_rpc_file_if_ours` only removes `rpc.json` when the recorded `pid` matches the exiting process, and `options.rs` writes atomically. |
| Remote &amp; Local Paths | Traversal / illegal MTP names | `VirtualPath::parse` and `validate_segment` reject empty segments, `.` / `..`, `//`, `\`, NUL/control characters, and names > 254 UTF-16 code units. Local target filenames are sanitized against path separators before creating staging `.dbpart` files. |
| Memory Exhaustion | Large file transfers or oversized HTTP bodies | `router` enforces `DefaultBodyLimit::max(4 MiB)` for JSON-RPC control payloads while actual uploads/downloads stream directly between local disk and USB MTP in `256 KiB` chunks. |
| Privacy &amp; Exfiltration | Telemetry or unexpected uploads | Zero analytics, crash reporters, auto-updaters, or external HTTP clients exist anywhere in `db-mtp-engine`, `droidbridge`, or `droidbridge-window`. See [PRIVACY.md](../PRIVACY.md). |
