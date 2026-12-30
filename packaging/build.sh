#!/bin/bash
# Builds the release package: build/brain-<version>-macos-arm64.zip
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name="brain-$version-macos-arm64"
out="build/$name"

# Same result on every Mac: no settings from ~/.cargo/config.toml, and no folder names of the person who built it.
export RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$PWD=/brain"
export CARGO_TARGET_DIR="$PWD/target/package"
export MACOSX_DEPLOYMENT_TARGET=13.0

cargo build --release --locked -p brain
(cd app && pnpm install --frozen-lockfile --silent && pnpm -s tauri build)

rm -rf "$out" "$out.zip" && mkdir -p "$out"
cp "$CARGO_TARGET_DIR/release/brain" packaging/install.sh LICENSE "$out/"
ditto "$CARGO_TARGET_DIR/release/bundle/macos/Brain.app" "$out/Brain.app"
python3 packaging/notices.py > "$out/THIRD-PARTY.txt"
codesign --force --sign - --identifier fyi.shesha.brain.service "$out/brain" 2>/dev/null
codesign --verify --deep --strict "$out/Brain.app" "$out/brain"
if strings -a "$out/brain" "$out/Brain.app/Contents/MacOS/"* | grep -F "$HOME" >/dev/null; then
    echo "a program still names your home folder"; exit 1
fi
ditto -c -k --norsrc --keepParent "$out" "$out.zip"
echo "packed $out.zip ($(du -h "$out.zip" | cut -f1 | tr -d ' '), $(shasum -a 256 "$out.zip" | cut -d' ' -f1))"
