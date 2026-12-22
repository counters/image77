#!/usr/bin/env python3
"""Generate the latest.json release manifest for image77.

The manifest describes the published GitHub release: metadata, release notes,
per-platform artifacts with download URLs and hashes, and source provenance.

Linux builds are published in compatibility tiers. Each tier records the
minimum glibc version required by its binary, detected from the binary's
GLIBC_* symbol versions with objdump. install.sh reads that field and picks
the newest tier the system can run.

The manifest is kept in a stable, line-oriented layout: two-space indentation,
one scalar field per line. install.sh parses it with sed; keep this layout when
extending the manifest.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
import sys
import tarfile
import tempfile
from datetime import datetime, timezone
from pathlib import Path

SCHEMA_VERSION = 2
NAME = "image77"

# Platform keys follow the Tauri updater OS-ARCH convention
# (linux/darwin/windows + x86_64/aarch64); archive file names stay user-friendly.
# `detect_glibc` marks Linux archives whose binary needs a glibc check.
# install.sh expects Linux keys ordered from newest build to oldest build.
ARTIFACTS = {
    "linux-x86_64": {
        "file": "image77-linux-x86_64.tar.gz",
        "target": "x86_64-unknown-linux-gnu",
        "format": "tar.gz",
        "detect_glibc": True,
    },
    "linux-x86_64-legacy-24.04": {
        "file": "image77-linux-x86_64-legacy-24.04.tar.gz",
        "target": "x86_64-unknown-linux-gnu",
        "format": "tar.gz",
        "detect_glibc": True,
    },
    "linux-x86_64-legacy": {
        "file": "image77-linux-x86_64-legacy.tar.gz",
        "target": "x86_64-unknown-linux-gnu",
        "format": "tar.gz",
        "detect_glibc": True,
    },
    "darwin-aarch64": {
        "file": "image77-macos-aarch64.tar.gz",
        "target": "aarch64-apple-darwin",
        "format": "tar.gz",
    },
    "darwin-x86_64": {
        "file": "image77-macos-x86_64.tar.gz",
        "target": "x86_64-apple-darwin",
        "format": "tar.gz",
    },
    "windows-x86_64": {
        "file": "image77-windows-x86_64.zip",
        "target": "x86_64-pc-windows-msvc",
        "format": "zip",
    },
}

CHUNK_SIZE = 1024 * 1024
GLIBC_VERSION_RE = re.compile(r"GLIBC_(\d+(?:\.\d+)+)")


def file_hashes(path: Path) -> tuple[str, str]:
    """Return (sha256, sha512) hex digests computed in a single pass."""
    sha256 = hashlib.sha256()
    sha512 = hashlib.sha512()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(CHUNK_SIZE), b""):
            sha256.update(chunk)
            sha512.update(chunk)
    return sha256.hexdigest(), sha512.hexdigest()


def detect_glibc(archive: Path) -> str:
    """Return the minimum glibc version required by the archive's binary."""
    with tarfile.open(archive, "r:gz") as tar:
        member = None
        for candidate in tar.getmembers():
            name = candidate.name
            if name.startswith("./"):
                name = name[2:]
            if name == NAME and candidate.isfile():
                member = candidate
                break
        if member is None:
            raise SystemExit(f"{archive}: {NAME} binary not found in archive")
        binary_data = tar.extractfile(member).read()

    with tempfile.NamedTemporaryFile(prefix="image77-glibc-", suffix=".bin") as binary:
        binary.write(binary_data)
        binary.flush()
        try:
            result = subprocess.run(
                ["objdump", "-T", binary.name],
                check=False,
                capture_output=True,
                text=True,
            )
        except FileNotFoundError:
            raise SystemExit(
                "objdump not found; install binutils to detect glibc requirements"
            )
        if result.returncode != 0:
            raise SystemExit(f"objdump failed for {archive}: {result.stderr.strip()}")

    versions = GLIBC_VERSION_RE.findall(result.stdout)
    if not versions:
        raise SystemExit(f"{archive}: no GLIBC symbol versions found")
    return max(
        versions,
        key=lambda version: tuple(int(part) for part in version.split(".")),
    )


def require_env(name: str) -> str:
    value = os.environ.get(name, "").strip()
    if not value:
        raise SystemExit(f"{name} environment variable is required")
    return value


def main() -> int:
    tag = require_env("TAG")
    repository = require_env("REPOSITORY")
    release_url = require_env("RELEASE_URL")
    workflow_run_url = require_env("WORKFLOW_RUN_URL")
    commit_sha = require_env("COMMIT_SHA")

    published_at = os.environ.get("PUBLISHED_AT", "").strip()
    if not published_at:
        published_at = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

    notes = os.environ.get("RELEASE_BODY", "").strip()
    prerelease = os.environ.get("PRERELEASE", "").strip().lower() == "true"

    dist = Path(os.environ.get("DIST", "dist"))

    platforms = {}
    missing = []
    for key, spec in ARTIFACTS.items():
        path = dist / spec["file"]
        if not path.is_file():
            missing.append(str(path))
            continue
        sha256, sha512 = file_hashes(path)
        entry = {
            "file": spec["file"],
            "url": f"https://github.com/{repository}/releases/download/{tag}/{spec['file']}",
            "target": spec["target"],
            "format": spec["format"],
            "size": path.stat().st_size,
            "sha256": sha256,
            "sha512": sha512,
        }
        if spec.get("detect_glibc"):
            entry["glibc"] = detect_glibc(path)
        platforms[key] = entry

    if missing:
        print(f"missing release artifacts: {', '.join(missing)}", file=sys.stderr)
        return 1

    version = tag[1:] if tag.startswith("v") else tag
    manifest = {
        "schemaVersion": SCHEMA_VERSION,
        "name": NAME,
        "version": version,
        "tag": tag,
        "channel": "stable",
        "prerelease": prerelease,
        "publishedAt": published_at,
        "releaseUrl": release_url,
        "notes": notes,
        "platforms": platforms,
        "source": {
            "repository": f"https://github.com/{repository}",
            "commit": commit_sha,
            "workflowRun": workflow_run_url,
        },
    }

    output = dist / "latest.json"
    output.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {output} ({tag})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
