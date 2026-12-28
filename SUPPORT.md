# Support

## Before Opening an Issue

1. Check [docs/troubleshooting.md](docs/troubleshooting.md) — most Android MTP issues stem from:
   - Phone USB mode remaining on **No data transfer**, **Charging only**, or **MIDI** instead of **File Transfer (MTP)**.
   - Another macOS app (`Photos`, `Image Capture`, `ptpcamerad`, `Android File Transfer`, or `MacDroid`) holding exclusive USB access.
2. Check [docs/hardware-verification.md](docs/hardware-verification.md) to see what device flows have been tested.

## Getting Help

- **Bug Reports**: Open an issue with the **Bug Report** template in GitHub Issues (`.github/ISSUE_TEMPLATE/bug_report.yml`).
- **Feature Requests**: Use the **Feature Request** template (`.github/ISSUE_TEMPLATE/feature_request.yml`).
- **RustyFiles Integration Issues**: Mention whether you installed DroidBridge via RustyFiles **Settings → Add-ons** or built RustyFiles with [docs/rustyfiles-macos-host-adapter.patch](docs/rustyfiles-macos-host-adapter.patch).
- **Security Vulnerabilities**: Follow [SECURITY.md](SECURITY.md) instead of filing a public issue.
