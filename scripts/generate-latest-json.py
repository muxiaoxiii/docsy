#!/usr/bin/env python3
"""Generate latest.json update manifest for Docsy GitHub & self-hosted releases."""

import argparse
import hashlib
import json
from datetime import datetime, timezone
from pathlib import Path
from typing import Optional, Tuple


def classify_artifact(name: str) -> Optional[Tuple[str, str]]:
    lower = name.lower()
    if lower.endswith(".app.tar.gz") or lower.endswith(".dmg"):
        if "aarch64" in lower or "arm64" in lower:
            return ("macos", "aarch64")
        if "x64" in lower or "x86_64" in lower or "intel" in lower:
            return ("macos", "x86_64")
        return None
    if lower.endswith(".exe"):
        if "x86_64" in lower:
            return ("windows", "x86_64")
        if "x86" in lower or "i686" in lower:
            return ("windows", "x86")
        return ("windows", "x86_64")
    return None


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def build_latest_manifest(
    *,
    version: str,
    tag: str,
    repo: str,
    notes: str,
    artifacts: list[Path],
    published_at: Optional[str] = None,
) -> dict:
    clean_version = version.strip().lstrip("vV")
    clean_tag = tag.strip() if tag.strip() else f"v{clean_version}"
    stamp = published_at or datetime.now(timezone.utc).isoformat()
    assets = []

    for artifact in sorted(artifacts, key=lambda p: p.name):
        if not artifact.is_file():
            raise FileNotFoundError(f"Release artifact not found: {artifact}")
        classified = classify_artifact(artifact.name)
        if not classified:
            continue
        os_name, arch_name = classified
        assets.append(
            {
                "name": artifact.name,
                "url": artifact.name,
                "os": os_name,
                "arch": arch_name,
                "size": artifact.stat().st_size,
                "sha256": sha256_file(artifact),
            }
        )

    if not assets:
        raise ValueError("No recognized desktop release artifacts found for latest.json")

    return {
        "version": clean_version,
        "releaseName": f"Docsy v{clean_version}",
        "releaseNotes": notes.strip(),
        "publishedAt": stamp,
        "releaseUrl": f"https://github.com/{repo}/releases/tag/{clean_tag}",
        "assets": assets,
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--version", required=True)
    parser.add_argument("--tag", default="")
    parser.add_argument("--repo", default="muxiaoxiii/docsy")
    parser.add_argument("--notes-file", default="")
    parser.add_argument("--out", required=True)
    parser.add_argument("artifacts", nargs="*")
    args = parser.parse_args()

    notes = ""
    if args.notes_file:
        notes_path = Path(args.notes_file)
        if not notes_path.is_file():
            raise FileNotFoundError(f"Release notes file not found: {notes_path}")
        notes = notes_path.read_text(encoding="utf-8")

    manifest = build_latest_manifest(
        version=args.version,
        tag=args.tag,
        repo=args.repo,
        notes=notes,
        artifacts=[Path(p) for p in args.artifacts],
    )
    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"Generated {out_path} with {len(manifest['assets'])} assets for v{manifest['version']}")


if __name__ == "__main__":
    main()
