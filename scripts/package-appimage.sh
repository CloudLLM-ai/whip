#!/bin/sh
# Builds dist/Whip-<version>-<arch>.AppImage from target/release/whip.
# Needs appimagetool on PATH (CI downloads it; see .github/workflows/release.yml).
set -eu
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ARCH=$(uname -m)
APPDIR=target/appimage/Whip.AppDir
mkdir -p dist
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin"
cp target/release/whip "$APPDIR/usr/bin/whip"
cp packaging/linux/whip.desktop "$APPDIR/whip.desktop"
cp packaging/whip.png "$APPDIR/whip.png"
ln -s usr/bin/whip "$APPDIR/AppRun"
export ARCH
appimagetool "$APPDIR" "dist/Whip-$VERSION-$ARCH.AppImage"
