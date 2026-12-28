#!/usr/bin/env python3
"""Verify SVG XML validity and relative Markdown links across DroidBridge docs."""

from __future__ import annotations

import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path
from urllib.parse import unquote

LINK_RE = re.compile(r"(?:src|href)=\"([^\"]+)\"|!?\[[^\]]*\]\(([^)]+)\)")


def check_svgs(root: Path) -> list[str]:
    errors: list[str] = []
    svgs = sorted((root / "assets").rglob("*.svg"))
    if not svgs:
        return ["No SVG files found under assets/"]
    for svg in svgs:
        try:
            ET.parse(svg)
        except ET.ParseError as exc:
            errors.append(f"Invalid SVG {svg.relative_to(root)}: {exc}")
    return errors


def check_markdown_links(root: Path) -> list[str]:
    errors: list[str] = []
    md_files = (
        sorted(root.glob("*.md"))
        + sorted((root / "docs").rglob("*.md"))
        + sorted((root / "assets").rglob("*.md"))
        + sorted((root / "addon").rglob("*.md"))
    )
    for md in md_files:
        text = md.read_text(encoding="utf-8")
        # Skip fenced code blocks
        stripped = re.sub(r"```.*?```", "", text, flags=re.DOTALL)
        for attr_target, md_target in LINK_RE.findall(stripped):
            raw = (attr_target or md_target).strip()
            if not raw or raw.startswith(("#", "http://", "https://", "mailto:", "file://")):
                continue
            target = unquote(raw.split("#", 1)[0].split(" ", 1)[0])
            if not target:
                continue
            resolved = (md.parent / target).resolve()
            if not resolved.exists():
                errors.append(f"Broken link in {md.relative_to(root)}: {raw} -> {resolved}")
    return errors


def main() -> int:
    root = Path(__file__).resolve().parent.parent
    errors = check_svgs(root) + check_markdown_links(root)
    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        return 1
    print("OK: all SVG assets and relative Markdown links validated.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
