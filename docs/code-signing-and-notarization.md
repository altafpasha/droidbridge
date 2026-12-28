# macOS Code Signing and Notarization

## Current Local Build Status

Local builds produced via `scripts/package-macos.sh` without Apple Developer credentials are **ad-hoc signed** (`codesign --force --sign -`):

- Both `DroidBridge.app/Contents/MacOS/droidbridge-window` and the outer `DroidBridge.app` bundle receive an ad-hoc Mach-O/bundle signature.
- Local verification (`codesign --verify --strict --deep`) succeeds for ad-hoc execution on the build machine.
- Ad-hoc builds are **not** Apple Developer ID signed and **not** notarized, so Gatekeeper will quarantine downloads fetched from the internet unless signed and notarized in CI (or launched after explicit local authorization when installed by RustyFiles).

## Production CI Signing & Notarization Flow

`.github/workflows/release.yml` and `scripts/package-macos.sh` support full Developer ID signing and Apple notarization whenever the repository secrets are configured:

1. **Signing Identity (`APPLE_SIGN_IDENTITY`)**:
   - Exported Developer ID Application `.p12` certificate imported into a temporary build keychain in CI (`APPLE_CERTIFICATE_P12` + `APPLE_CERTIFICATE_PASSWORD`).
   - Signs inner executables first (`droidbridge-window`, then `droidbridge` via outer bundle signature) with `--options runtime --timestamp`.
   - Verified via `codesign --verify --strict --deep DroidBridge.app`.

2. **USB Access Under Hardened Runtime**:
   - DroidBridge is **not** App-Sandbox-restricted (`nusb` communicates directly with Apple IOKit USB interfaces for MTP).
   - Hardened Runtime (`--options runtime`) does not block standard IOKit USB device claims when the app is unsandboxed; no JIT/unsigned-executable entitlements are required for GPUI (`runtime_shaders` compiles Metal shaders through Apple's runtime APIs rather than unsigned JIT pages).

3. **Apple Notarization (`NOTARY_PROFILE` / App Store Connect API Key)**:
   - Packages signed `DroidBridge.app` into a temporary zip with `ditto -c -k --keepParent`.
   - Submits via `xcrun notarytool submit ... --wait`.
   - Staples the notarization ticket with `xcrun stapler staple DroidBridge.app` and checks `xcrun stapler validate DroidBridge.app`.
   - Finally creates the release zip (`droidbridge-<version>-macos-<arch>.zip`) and `.sha256`.

## Required GitHub Actions Secrets for Signed/Notarized Releases

- `APPLE_CERTIFICATE_P12`: Base64-encoded Developer ID Application `.p12`.
- `APPLE_CERTIFICATE_PASSWORD`: Export password for the `.p12`.
- `APPLE_SIGN_IDENTITY`: Certificate common name, e.g., `Developer ID Application: <Org> (<TEAMID>)`.
- `NOTARY_APPLE_ID`, `NOTARY_APP_PASSWORD`, `NOTARY_TEAM_ID` (or App Store Connect API key credentials) to store a keychain profile for `xcrun notarytool`.

Until those secrets are provisioned on `altafpasha/droidbridge`, tagged workflows build unsigned/ad-hoc-signed archives and skip notarization cleanly instead of failing.
