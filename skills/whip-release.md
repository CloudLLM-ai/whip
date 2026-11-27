---
name: whip-release
description: >
  Cutting a Whip release: version bump, changelog, tag, and the release
  workflow that builds installers for macOS (.dmg, .pkg), Windows (.msi) and
  Linux (.deb, .rpm, .AppImage) into a draft GitHub release.
triggers:
  - release
  - tag
  - version bump
  - installer
  - package
  - dmg
  - msi
  - deb
  - rpm
  - appimage
---

# Whip Release

## Steps

1. All gates green on `master` (`whip-engineering.md`), CI green.
2. Bump `version` in the root `Cargo.toml` (`[workspace.package]`) and the
   `whip-core` / `whip-macos` versions in `[workspace.dependencies]`. Run
   `cargo check` so `Cargo.lock` updates.
3. Rename the `UNRELEASED` block in `changelog.txt` to
   `<version> <MON/DD/YYYY>` and start a new empty `UNRELEASED` above it.
4. Commit: `chore(release): v<version>`.
5. Tag and push: `git tag v<version> && git push origin master v<version>`.
6. `.github/workflows/release.yml` builds the installers and opens a **draft**
   release with all of them. Download one per OS, smoke-test it
   (`whip --help`, `whip --stdin`), then publish the draft.

## Installers

| OS | Command | Tooling | Output |
|----|---------|---------|--------|
| Linux | `make package-deb` | cargo-deb (`[package.metadata.deb]` in `crates/whip/Cargo.toml`) | `target/debian/*.deb` |
| Linux | `make package-rpm` | cargo-generate-rpm (`[package.metadata.generate-rpm]`) | `target/generate-rpm/*.rpm` |
| Linux | `make package-appimage` | `scripts/package-appimage.sh` + appimagetool | `dist/*.AppImage` |
| macOS | `make package-macos` | `scripts/package-macos.sh`: universal binary (lipo), `Whip.app` from `packaging/macos/Info.plist` (`LSUIElement`), `hdiutil`, `pkgbuild` | `dist/*.dmg`, `dist/*.pkg` |
| Windows | `make package-msi` | cargo-wix + WiX v3 (`crates/whip/wix/main.wxs`) | `target/wix/*.msi` |

## Licensing

Whip is MIT (`LICENSE`), like cloudllm and mentisdb. Every `Cargo.toml`
`license` field, `[package.metadata.deb]` (`license-file`),
`[package.metadata.generate-rpm]`, `crates/whip/wix/main.wxs` (bundles
`LICENSE`) and `packaging/macos/Info.plist` (copyright string) must agree.

## Not done yet

- **Signing and notarization.** Installers are unsigned. macOS needs a
  Developer ID and `notarytool`; Windows needs a code-signing certificate.
  Accessibility grants on macOS are tied to the signature, so this matters
  before real use.
- **crates.io.** Crates are not published; check names before the first
  publish (`whip` may be taken).

## Version history

- **2026-11-26**: Initial release skill (installers and draft release on tags).
- **2026-11-27**: Licensing section (MIT).
