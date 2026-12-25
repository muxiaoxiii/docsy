#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_SRC="$SCRIPT_DIR/docsy-cli"
DEST_DIR="${HOME}/.local/bin"
SKILL_DEST=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --bin-dir)
      if [[ $# -lt 2 || -z "${2:-}" ]]; then
        echo "Error: --bin-dir requires a directory path" >&2
        exit 2
      fi
      DEST_DIR="$2"
      shift 2
      ;;
    --skill-dir)
      if [[ $# -lt 2 || -z "${2:-}" ]]; then
        echo "Error: --skill-dir requires a directory path" >&2
        exit 2
      fi
      SKILL_DEST="$2"
      shift 2
      ;;
    -h|--help)
      echo "Usage: ./install.sh [--bin-dir ~/.local/bin] [--skill-dir ~/.claude/skills/docsy-cli]"
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
  esac
done

if [[ ! -f "$BIN_SRC" ]]; then
  echo "Error: docsy-cli binary not found at $BIN_SRC" >&2
  echo "Build it first with: cargo build --release --manifest-path src-tauri/Cargo.toml --locked --features cli-bin --bin docsy-cli" >&2
  exit 1
fi

mkdir -p "$DEST_DIR"
cp "$BIN_SRC" "$DEST_DIR/docsy-cli"
chmod +x "$DEST_DIR/docsy-cli"
echo "Installed binary -> $DEST_DIR/docsy-cli"

if [[ -n "$SKILL_DEST" ]]; then
  mkdir -p "$SKILL_DEST"
  cp "$SCRIPT_DIR/SKILL.md" "$SKILL_DEST/SKILL.md"
  echo "Installed skill  -> $SKILL_DEST/SKILL.md"
fi

case ":${PATH}:" in
  *":$DEST_DIR:"*) ;;
  *)
    echo "Tip: add '$DEST_DIR' to PATH, e.g. export PATH=\"$DEST_DIR:\$PATH\""
    ;;
esac
