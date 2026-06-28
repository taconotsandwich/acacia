#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
APP_DIR="$ROOT_DIR/target/dev-app/acacia-launcher.app"
APP_NAME="acacia-launcher"
BUNDLE_ID="dev.acacia.launcher"
PROFILE="debug"
CLEAN=0

usage() {
  cat <<'EOF'
Usage: scripts/build-launcher.sh [options]

Builds the Acacia launcher for Fedora, Ubuntu, SteamOS, or Apple Silicon macOS.
macOS stages target/dev-app/acacia-launcher.app. Linux builds the native launcher binary.

Options:
  --clean     Clean launcher build artifacts before building.
  --release   Build release artifacts.
  -h, --help  Show this help.
EOF
}

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

require_tool() {
  command -v "$1" > /dev/null 2>&1 || die "$1 is required"
}

host_platform() {
  local os
  local arch
  os="$(uname -s)"
  arch="$(uname -m)"

  case "$os" in
    Darwin)
      [[ "$arch" == "arm64" ]] || die "macOS builds require Apple Silicon arm64, got $arch"
      printf '%s\n' "macos"
      ;;
    Linux)
      printf '%s\n' "linux"
      ;;
    *)
      die "unsupported OS: $os. Supported hosts are Fedora, Ubuntu, SteamOS, and Apple Silicon macOS."
      ;;
  esac
}

build_rust() {
  local cargo_args=(build -p acacia-launcher)
  if [[ "$PROFILE" == "release" ]]; then
    cargo_args+=(--release)
  fi
  cargo "${cargo_args[@]}"
}

clean_artifacts() {
  rm -rf "$APP_DIR"
  cargo clean -p acacia-launcher
}

launcher_binary() {
  printf '%s\n' "$ROOT_DIR/target/$PROFILE/acacia-launcher"
}

stage_macos_app() {
  local bin=$1
  local macos_dir="$APP_DIR/Contents/MacOS"

  [[ -x "$bin" ]] || die "missing launcher binary: $bin"

  mkdir -p "$macos_dir" "$APP_DIR/Contents/Resources"
  ln -sf "$bin" "$macos_dir/acacia-launcher-bin"

  cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDisplayName</key>
	<string>Acacia Launcher</string>
	<key>CFBundleExecutable</key>
	<string>$APP_NAME</string>
	<key>CFBundleIdentifier</key>
	<string>$BUNDLE_ID</string>
	<key>CFBundleName</key>
	<string>Acacia Launcher</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>0.1.0</string>
	<key>CFBundleVersion</key>
	<string>1</string>
	<key>LSMinimumSystemVersion</key>
	<string>13.0</string>
	<key>NSDesktopFolderUsageDescription</key>
	<string>Acacia Launcher opens and manages local project folders.</string>
	<key>NSDocumentsFolderUsageDescription</key>
	<string>Acacia Launcher opens and manages local project folders.</string>
	<key>NSDownloadsFolderUsageDescription</key>
	<string>Acacia Launcher opens and manages local project folders.</string>
	<key>NSRemovableVolumesUsageDescription</key>
	<string>Acacia Launcher opens and manages local project folders.</string>
</dict>
</plist>
EOF

  cat > "$APP_DIR/Contents/PkgInfo" <<'EOF'
APPL????
EOF

  cat > "$macos_dir/$APP_NAME" <<EOF
#!/usr/bin/env bash
set -euo pipefail
cd "$ROOT_DIR"
exec "\$(dirname "\${BASH_SOURCE[0]}")/acacia-launcher-bin"
EOF
  chmod +x "$macos_dir/$APP_NAME"
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --clean)
      CLEAN=1
      ;;
    --release)
      PROFILE="release"
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      printf 'unknown option: %s\n' "$1" >&2
      usage >&2
      exit 2
      ;;
  esac
  shift
done

cd "$ROOT_DIR"
require_tool cargo

PLATFORM="$(host_platform)"
if [[ "$CLEAN" == "1" ]]; then
  clean_artifacts
fi
build_rust

BIN="$(launcher_binary)"
case "$PLATFORM" in
  macos)
    stage_macos_app "$BIN"
    printf 'launcher app: %s\n' "$APP_DIR"
    ;;
  linux)
    printf 'launcher binary: %s\n' "$BIN"
    ;;
esac
