#!/bin/sh
# Builds a universal Whip.app, then dist/Whip-<version>.dmg and dist/Whip-<version>.pkg.
# Unsigned: signing and notarization need the cloudllm-ai Developer ID (not set up yet).
set -eu
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP=target/macos/Whip.app
mkdir -p dist

for t in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target add "$t" >/dev/null
    cargo build --release -p whip --target "$t"
done

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/whip" \
    target/aarch64-apple-darwin/release/whip target/x86_64-apple-darwin/release/whip
sed "s/__VERSION__/$VERSION/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"
cp packaging/whip.png "$APP/Contents/Resources/whip.png"

hdiutil create -volname Whip -srcfolder "$APP" -ov -format UDZO "dist/Whip-$VERSION.dmg"
pkgbuild --component "$APP" --install-location /Applications \
    --identifier ai.cloudllm.whip --version "$VERSION" "dist/Whip-$VERSION.pkg"
echo "Built dist/Whip-$VERSION.dmg and dist/Whip-$VERSION.pkg"
