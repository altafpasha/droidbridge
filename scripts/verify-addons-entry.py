#!/usr/bin/env python3
"""Validate a RustyFiles addons.json entry against the official manifest schema."""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
import zipfile
from pathlib import Path


REQUIRED_FIELDS = {"id", "name", "version", "license", "summary", "description", "files"}
REQUIRED_ZIP_ENTRIES = (
    "DroidBridge.app/Contents/MacOS/droidbridge",
    "DroidBridge.app/Contents/MacOS/droidbridge-window",
    "DroidBridge.app/Contents/Info.plist",
    "DroidBridge.app/Contents/Resources/AppIcon.icns",
    "LICENSE",
    "PRIVACY.md",
    "README.md",
)


def sha256_file(path: Path) -> tuple[str, int]:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(1024 * 1024):
            h.update(chunk)
    return h.hexdigest(), path.stat().st_size


def verify_zip_layout(zip_path: Path) -> None:
    with zipfile.ZipFile(zip_path, "r") as zf:
        names = set(zf.namelist())
        for req in REQUIRED_ZIP_ENTRIES:
            if req not in names:
                raise SystemExit(f"missing required archive member {req!r} in {zip_path}")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("manifest", type=Path, help="Path to addons.json or single-entry JSON")
    parser.add_argument("--addon-id", default="droidbridge")
    parser.add_argument("--dist-dir", type=Path, default=None, help="Verify local macos-*.zip against entry")
    parser.add_argument("--allow-file-urls", action="store_true")
    args = parser.parse_args()

    raw = json.loads(args.manifest.read_text(encoding="utf-8"))
    if isinstance(raw, dict) and isinstance(raw.get("addons"), list):
        matches = [item for item in raw["addons"] if item.get("id") == args.addon_id]
        if not matches:
            raise SystemExit(f"addon id {args.addon_id!r} not found in {args.manifest}")
        entry = matches[0]
    elif isinstance(raw, list):
        matches = [item for item in raw if item.get("id") == args.addon_id]
        if not matches:
            raise SystemExit(f"addon id {args.addon_id!r} not found in {args.manifest}")
        entry = matches[0]
    else:
        entry = raw

    missing = REQUIRED_FIELDS - set(entry.keys())
    if missing:
        raise SystemExit(f"missing required fields: {sorted(missing)}")

    files = entry.get("files", {})
    if not isinstance(files, dict) or not files:
        raise SystemExit("files must be a non-empty object keyed by platform")

    version = entry["version"]
    for plat, meta in files.items():
        url = meta.get("url", "")
        sha = meta.get("sha256", "")
        size = meta.get("size")
        allowed_schemes = ("https://", "file://") if args.allow_file_urls else ("https://",)
        if not url.startswith(allowed_schemes):
            raise SystemExit(f"{plat}: url must start with {allowed_schemes} (got {url!r})")
        if len(sha) != 64 or any(c not in "0123456789abcdef" for c in sha):
            raise SystemExit(f"{plat}: invalid sha256 {sha!r}")
        if not isinstance(size, int) or size <= 0:
            raise SystemExit(f"{plat}: invalid byte size {size!r}")

        if args.dist_dir is not None:
            candidate = args.dist_dir / f"droidbridge-{version}-{plat}.zip"
            if not candidate.exists():
                raise SystemExit(f"{plat}: expected archive {candidate} not found")
            verify_zip_layout(candidate)
            actual_sha, actual_size = sha256_file(candidate)
            if actual_sha != sha:
                raise SystemExit(f"{plat}: sha256 mismatch: manifest={sha} actual={actual_sha}")
            if actual_size != size:
                raise SystemExit(f"{plat}: size mismatch: manifest={size} actual={actual_size}")
            print(f"OK {plat}: {candidate.name} ({actual_size} bytes, {actual_sha})")

    print(f"Validated manifest entry for {entry['id']} v{version} ({len(files)} platforms)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
