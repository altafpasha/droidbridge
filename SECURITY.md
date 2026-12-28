# Security Policy

## Scope & Threat Model

DroidBridge exposes an authenticated local JSON-RPC 2.0 server strictly bound to `127.0.0.1` so local frontends (`droidbridge-window` and RustyFiles) can control USB MTP sessions.

Core controls enforced in code:

- **Loopback-only binding**: `droidbridge serve` binds `127.0.0.1:0` (never `0.0.0.0`).
- **Per-session bearer secret**: 256-bit random hex token (`getrandom::fill`) written to `rpc.json` (`0600` mode on Unix via atomic `.tmp` rename), verified with constant-time byte comparison.
- **Browser CSRF & DNS-rebinding protection**: requests without an exact `Host` of `127.0.0.1:<port>` or `localhost:<port>`, or carrying any cross-origin `Origin` header, are rejected with `403 Forbidden`.
- **Canonical path validation**: rejects empty paths, `..` / `.`, NUL bytes, backslashes, control characters, and UTF-16 segment overflows (`> 254` code units).
- **Zero external network calls**: no telemetry, auto-updaters, or remote endpoints exist in the daemon or UI.

See [docs/security-model.md](docs/security-model.md) for implementation references.

## Reporting a Vulnerability

If you discover a security vulnerability (especially around local RPC authentication bypass, path traversal, privilege escalation, or memory/USB parsing issues):

1. **Do not** open a public GitHub issue with exploit details before maintainers can investigate.
2. Report privately via GitHub **Security Advisories** (**Security → Advisories → Report a vulnerability**) on `altafpasha/droidbridge`.
3. Include affected versions, reproduction steps, and impact assessment.

Maintainers will acknowledge reports promptly, validate fixes in code and tests, and coordinate advisory notes with release updates.
