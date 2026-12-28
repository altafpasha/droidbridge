## Summary

<!-- Briefly describe what this PR changes and why. -->

## Affected Crates / Files

- [ ] `crates/db-mtp-engine`
- [ ] `crates/droidbridge`
- [ ] `crates/droidbridge-window`
- [ ] `docs/` / `.github/` / packaging scripts
- [ ] RustyFiles host adapter patch (`docs/rustyfiles-macos-host-adapter.patch`)

## Verification

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace --locked`
- [ ] Physical Android USB hardware test (`scripts/hardware-smoke-test.py`) — if applicable, state device model & Android version:
- [ ] Verified no invented release URLs, fake test outputs, or unintended license/host changes.
