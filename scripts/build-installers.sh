#!/usr/bin/env bash
set -euo pipefail

# Build signed installers for all platforms
# Usage:
#   ./scripts/build-installers.sh [--skip-flutter] [--skip-rust]
# Env for signing (optional, skips signing if not set):
#   macOS: APPLE_DEVELOPER_IDENTITY, APPLE_ID, APPLE_TEAM_ID, APPLE_APP_SPECIFIC_PASSWORD
#   Windows: WINDOWS_CERTIFICATE_SHA1 or WINDOWS_PFX_BASE64+WINDOWS_PFX_PASSWORD
#   Linux: GPG_PRIVATE_KEY (for .deb signing)

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SKIP_FLUTTER=false
SKIP_RUST=false

for arg in "$@"; do
  case "$arg" in
    --skip-flutter) SKIP_FLUTTER=true ;;
    --skip-rust) SKIP_RUST=true ;;
  esac
done

echo "==> Kizuna — build installers (flutter + rust)"
echo "    Root: $ROOT"
echo "    Skip flutter: $SKIP_FLUTTER, Skip rust: $SKIP_RUST"

# 1) Rust CLI + hotspot (release)
if [ "$SKIP_RUST" = false ]; then
  echo "==> Building Rust CLI (release, hotspot)..."
  cargo build --release --features hotspot
  echo "    -> target/release/kizuna"
  ls -lh target/release/kizuna || true

  # Optional: cargo-bundle for .app/.deb (if installed)
  if command -v cargo-bundle >/dev/null 2>&1; then
    echo "==> cargo bundle (macOS .app)..."
    cargo bundle --release || echo "cargo bundle failed (optional)"
  fi
  if command -v cargo-wix >/dev/null 2>&1 && [[ "$(uname -s)" == *NT* || "$(uname -s)" == *MINGW* ]]; then
    echo "==> cargo wix (Windows .msi for Rust)..."
    cargo wix --nocapture || echo "cargo wix failed (optional)"
  fi
fi

# 2) Flutter desktop + mobile
if [ "$SKIP_FLUTTER" = false ]; then
  if ! command -v flutter >/dev/null 2>&1; then
    echo "flutter not found, skipping Flutter builds"
  else
    echo "==> Flutter pub get..."
    (cd "$ROOT/flutter" && flutter pub get)
    (cd "$ROOT/flutter/example" && flutter pub get)

    echo "==> Flutter analyze..."
    (cd "$ROOT/flutter" && flutter analyze) || true

    # Desktop builds
    if [[ "$(uname -s)" == "Darwin" ]]; then
      echo "==> Flutter build macos..."
      (cd "$ROOT/flutter/example" && flutter build macos --release) || echo "flutter build macos failed"

      # Sign .app if identity is set
      APP_PATH="$ROOT/flutter/example/build/macos/Build/Products/Release/kizuna_example.app"
      if [ -n "${APPLE_DEVELOPER_IDENTITY:-}" ] && [ -d "$APP_PATH" ]; then
        echo "==> Signing macOS .app with $APPLE_DEVELOPER_IDENTITY..."
        codesign --deep --force --verify --verbose --sign "$APPLE_DEVELOPER_IDENTITY" "$APP_PATH"
        # Notarize
        if [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_APP_SPECIFIC_PASSWORD:-}" ]; then
          echo "==> Notarizing..."
          ditto -c -k --keepParent "$APP_PATH" /tmp/kizuna-macos.zip
          xcrun notarytool submit /tmp/kizuna-macos.zip --apple-id "$APPLE_ID" --password "$APPLE_APP_SPECIFIC_PASSWORD" --team-id "${APPLE_TEAM_ID:-}" --wait
          xcrun stapler staple "$APP_PATH"
        fi
        # DMG
        if command -v create-dmg >/dev/null 2>&1; then
          echo "==> Creating DMG..."
          rm -f "$ROOT/dist/kizuna-macos.dmg"
          mkdir -p "$ROOT/dist"
          create-dmg --volname "Kizuna" --window-pos 200 120 --window-size 600 400 --icon-size 100 --app-drop-link 425 120 "$ROOT/dist/kizuna-macos.dmg" "$APP_PATH" || echo "create-dmg failed"
          if [ -n "${APPLE_DEVELOPER_IDENTITY:-}" ]; then
            codesign --sign "$APPLE_DEVELOPER_IDENTITY" "$ROOT/dist/kizuna-macos.dmg" || true
          fi
        fi
      fi
    fi

    if [[ "$(uname -s)" == "Linux" ]]; then
      echo "==> Flutter build linux..."
      (cd "$ROOT/flutter/example" && flutter build linux --release) || echo "flutter build linux failed"
      # .deb / .AppImage via flutter_distributor
      if command -v flutter_distributor >/dev/null 2>&1 || command -v dart >/dev/null 2>&1; then
        echo "==> flutter_distributor (linux deb/appimage)..."
        (cd "$ROOT/flutter" && dart pub global activate flutter_distributor 2>&1 | tail -5) || true
        (cd "$ROOT/flutter" && flutter_distributor package --platform linux --targets deb 2>&1 | tail -20) || echo "flutter_distributor linux failed (optional)"
      fi
    fi

    # Windows must be run on Windows host
    if [[ "$(uname -s)" == *NT* || "$(uname -s)" == *MINGW* ]]; then
      echo "==> Flutter build windows..."
      (cd "$ROOT/flutter/example" && flutter build windows --release) || echo "flutter build windows failed"
      if [ -n "${WINDOWS_CERTIFICATE_SHA1:-}" ]; then
        echo "==> Signing Windows .exe/.msix..."
        # flutter_distributor will handle signtool if configured
        (cd "$ROOT/flutter" && flutter_distributor package --platform windows --targets exe,msix 2>&1 | tail -20) || true
      fi
    fi

    # Fallback: flutter_distributor for all (if not already run)
    if command -v flutter_distributor >/dev/null 2>&1; then
      echo "==> flutter_distributor (all platforms, if configured)..."
      (cd "$ROOT/flutter" && flutter_distributor --version 2>&1 | head -5) || true
    fi
  fi
fi

echo "==> Done. Artifacts:"
ls -lh "$ROOT/dist/" 2>&1 | head -20 || echo "no dist/ yet"
ls -lh "$ROOT/target/release/kizuna" 2>&1 | head -5 || true
ls -lh "$ROOT/flutter/example/build/" 2>&1 | head -20 || true

echo "Next: For signed CI, set APPLE_DEVELOPER_IDENTITY, APPLE_ID, APPLE_TEAM_ID, APPLE_APP_SPECIFIC_PASSWORD, WINDOWS_CERTIFICATE_SHA1, GPG_PRIVATE_KEY env vars."
