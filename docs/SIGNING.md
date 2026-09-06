# Signing & Installers — Kizuna

This doc explains how to produce **signed** installers for macOS, Windows, and Linux (Flutter desktop + Rust CLI).

## One-time setup

### macOS (Developer ID Application + Notary)
1. Apple Developer Program → Certificates → **Developer ID Application** (e.g. `Developer ID Application: Ayush Jaipuriyar (TEAMID)`).
2. App Store Connect → Users → App-Specific Password for `APPLE_ID`.
3. Export env:
   ```bash
   export APPLE_DEVELOPER_IDENTITY="Developer ID Application: Ayush Jaipuriyar (TEAMID)"
   export APPLE_ID="you@example.com"
   export APPLE_TEAM_ID="TEAMID"
   export APPLE_APP_SPECIFIC_PASSWORD="abcd-efgh-ijkl-mnop"
   ```
4. Install: `brew install create-dmg` (for `.dmg`) and Xcode CLT `xcode-select --install`.

### Windows (Authenticode)
- EV cert or standard cert in Windows Certificate Store, or PFX file:
  ```bash
  export WINDOWS_CERTIFICATE_SHA1="A1B2C3..."  # certutil -store My
  # or
  export WINDOWS_PFX_BASE64="$(base64 -w0 mycert.pfx)"
  export WINDOWS_PFX_PASSWORD="..."
  ```
- Install WiX: `winget install WiXToolset.WiX` and Windows SDK `signtool`.

### Linux (GPG for .deb + AppImage)
```bash
gpg --full-generate-key  # RSA 4096
export GPG_PRIVATE_KEY="$(gpg --export-secret-keys --armor you@example.com)"
export GPG_KEY_ID="ABCD1234"
# For .deb: `dpkg-sig --sign builder kizuna_0.1.0_amd64.deb`
# For AppImage: `appimagetool` + `gpg --detach-sign`
```

## Build

### Local dev (no signing, still produces installers)
```bash
./scripts/build-installers.sh
# or skip one:
./scripts/build-installers.sh --skip-rust
flutter_distributor package --platform linux --targets deb,appimage
flutter_distributor package --platform macos --targets dmg
```

### CI (GitHub Actions — signed)
```yaml
# .github/workflows/release.yml
- name: Build signed installers
  env:
    APPLE_DEVELOPER_IDENTITY: ${{ secrets.APPLE_DEVELOPER_IDENTITY }}
    APPLE_ID: ${{ secrets.APPLE_ID }}
    APPLE_TEAM_ID: ${{ secrets.APPLE_TEAM_ID }}
    APPLE_APP_SPECIFIC_PASSWORD: ${{ secrets.APPLE_APP_SPECIFIC_PASSWORD }}
    WINDOWS_CERTIFICATE_SHA1: ${{ secrets.WINDOWS_CERTIFICATE_SHA1 }}
    GPG_PRIVATE_KEY: ${{ secrets.GPG_PRIVATE_KEY }}
  run: ./scripts/build-installers.sh
```

`flutter/distribute_options.yaml` already contains `sign: identity: $APPLE_DEVELOPER_IDENTITY` etc. — `flutter_distributor` will pick them up. For Rust CLI, `scripts/build-installers.sh` will run `codesign` / `signtool` / `dpkg-sig` if those env vars are set.

## Flutter desktop — why Flutter (not Tauri/Electron) for this project
- **Rust core reuse:** `flutter_rust_bridge` (already in `Cargo.toml:95`) generates Dart bindings from `src/hotspot`, `src/file_transfer` without JS bridge → 0-copy for file chunks vs Tauri's JS `invoke` + base64.
- **Single codebase:** `flutter/pubspec.yaml:25` already declares `android/ios/linux/macos/windows` — one `HotspotApi` in `lib/src/hotspot.dart` works everywhere via `MethodChannel('kizuna/hotspot')` + Rust FFI.
- **Hotspot native:** Android `WifiManager.startLocalOnlyHotspot` (Kotlin) and iOS `App-Prefs:root=INTERNET_TETHERING` (Swift) are ~20 lines each in `flutter/android/src/main/kotlin/.../KizunaPlugin.kt` and `flutter/ios/Classes/SwiftKizunaPlugin.swift` — Expo would still eject for this.

## Verify
```bash
cargo build --release --features hotspot
./target/release/kizuna hotspot --help
flutter analyze # → No issues found! (after `flutter pub get`)
# macOS: spctl -a -vv dist/kizuna-macos.dmg ; stapler validate dist/kizuna-macos.dmg
# Windows: signtool verify /pa dist/kizuna-windows.msix
# Linux: dpkg-sig --verify dist/kizuna_0.1.0_amd64.deb ; gpg --verify dist/kizuna.AppImage.sig
```
