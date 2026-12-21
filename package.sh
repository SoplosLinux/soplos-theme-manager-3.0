#!/usr/bin/env bash
# Builds the .deb of Soplos Theme Manager and moves it to the shared Descargas
# folder, then deletes the whole src-tauri/target, so builds (release and
# debug) do not fill the disk. The next build starts from scratch.
#
# Usage: ./package.sh

set -e

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEST_DIR="$HOME/Descargas/SoplosApps"
TARGET_DIR="$PROJECT_DIR/src-tauri/target"
BUNDLE_DIR="$TARGET_DIR/release/bundle"

cd "$PROJECT_DIR"
npm run tauri build

DEB="$(find "$BUNDLE_DIR/deb" -maxdepth 1 -name '*.deb' -print -quit)"
[[ -n "$DEB" ]] || { echo "ERROR: no .deb found in $BUNDLE_DIR/deb" >&2; exit 1; }

mkdir -p "$DEST_DIR"
mv "$DEB" "$DEST_DIR/"
echo "Moved to: $DEST_DIR/$(basename "$DEB")"

rm -rf "$TARGET_DIR"
echo "Cleaned up: $TARGET_DIR"
