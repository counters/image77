#!/usr/bin/env python3
"""Generate latest.json for the image77 release workflow artifacts."""

from __future__ import annotations

import hashlib
import json
import os
import sys
from datetime import datetime, timezone
from pathlib import Path

ARTIFACTS = {
    "linux-x86_64": "image77-linux-x86_64.tar.gz",
    "macos-aarch64": "image77-macos-aarch64.tar.gz",
    "macos-x86_64": "image77-macos-x86_64.tar.gz",
    "windows-x86_64": "image77-windows-x86_64.zip",
}

CHUNK_SIZE = 1024 * 1024


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(CHUNK_SIZE), b""):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> int:
    tag = os.environ.get("TAG", "").strip()
    if not tag:
        print("TAG environment variable is required", file=sys.stderr)
        return 1

    published_at = os.environ.get("PUBLISHED_AT", "").strip()
    if not published_at:
        published_at = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

    dist = Path(os.environ.get("DIST", "dist"))

    artifacts = {}
    missing = []
    for key, filename in ARTIFACTS.items():
        path = dist / filename
        if not path.is_file():
            missing.append(str(path))
            continue
        artifacts[key] = {
            "file": filename,
            "size": path.stat().st_size,
            "sha256": sha256_file(path),
        }

    if missing:
        print(f"missing release artifacts: {', '.join(missing)}", file=sys.stderr)
        return 1

    version = tag[1:] if tag.startswith("v") else tag
    manifest = {
        "version": version,
        "tag": tag,
        "published_at": published_at,
        "artifacts": artifacts,
    }

    output = dist / "latest.json"
    output.write_text(
        json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    print(f"wrote {output} ({tag})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
