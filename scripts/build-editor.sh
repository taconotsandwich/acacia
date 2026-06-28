#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
APP_DIR="$ROOT_DIR/target/dev-app/acacia.app"
APP_NAME="acacia"
BUNDLE_ID="dev.acacia.editor"
PROFILE="debug"
DOTNET_CONFIG="Debug"
CLEAN=0

usage() {
  cat <<'EOF'
Usage: scripts/build-editor.sh [options]

Builds the Acacia editor for Fedora, Ubuntu, SteamOS, or Apple Silicon macOS.
macOS stages target/dev-app/acacia.app. Linux builds the native editor binary.

Options:
  --clean     Clean editor build artifacts before building.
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

build_dotnet() {
  dotnet build "$ROOT_DIR/dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet
  dotnet build "$ROOT_DIR/dotnet/Acacia/Engine/Acacia.Engine.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet -p:AcaciaEditor=true
  dotnet build "$ROOT_DIR/dotnet/Acacia/Editor/Acacia.Editor.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet -p:AcaciaEditor=true
  dotnet build "$ROOT_DIR/dotnet/Acacia/FieldScanner/FieldScanner.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet
}

clean_dotnet() {
  dotnet clean "$ROOT_DIR/dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet
  dotnet clean "$ROOT_DIR/dotnet/Acacia/Engine/Acacia.Engine.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet
  dotnet clean "$ROOT_DIR/dotnet/Acacia/Editor/Acacia.Editor.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet
  dotnet clean "$ROOT_DIR/dotnet/Acacia/FieldScanner/FieldScanner.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet
}

clean_rust() {
  cargo clean -p acacia-editor-shell
}

build_rust() {
  local cargo_args=(build -p acacia-editor-shell)
  if [[ "$PROFILE" == "release" ]]; then
    cargo_args+=(--release)
  fi
  cargo "${cargo_args[@]}"
}

clean_artifacts() {
  rm -rf "$APP_DIR"
  clean_dotnet
  clean_rust
}

editor_binary() {
  printf '%s\n' "$ROOT_DIR/target/$PROFILE/acacia-editor-shell"
}

copy_dotnet_bundle() {
  local bundle_dir="$APP_DIR/Contents/lib/dotnet"
  local engine_dir="$ROOT_DIR/dotnet/Acacia/Engine/bin/$DOTNET_CONFIG/net10.0"
  local editor_dir="$ROOT_DIR/dotnet/Acacia/Editor/bin/$DOTNET_CONFIG/net10.0"
  local source_generator_dir="$ROOT_DIR/dotnet/Acacia/SourceGenerator/bin/$DOTNET_CONFIG/netstandard2.0"
  local field_scanner_dir="$ROOT_DIR/dotnet/Acacia/FieldScanner/bin/$DOTNET_CONFIG/net10.0"

  rm -rf "$bundle_dir"
  mkdir -p "$bundle_dir"
  cp "$engine_dir/Acacia.Engine.dll" "$bundle_dir/"
  cp "$editor_dir/Acacia.Editor.dll" "$bundle_dir/"
  cp "$editor_dir/Acacia.Editor.deps.json" "$bundle_dir/"
  cp "$editor_dir/Acacia.Editor.runtimeconfig.json" "$bundle_dir/"
  cp "$source_generator_dir/Acacia.SourceGenerator.dll" "$bundle_dir/"
  cp "$field_scanner_dir"/* "$bundle_dir/"
}

stage_macos_app() {
  local bin=$1
  local macos_dir="$APP_DIR/Contents/MacOS"

  [[ -x "$bin" ]] || die "missing editor binary: $bin"

  mkdir -p "$macos_dir" "$APP_DIR/Contents/Resources"
  ln -sf "$bin" "$macos_dir/acacia-editor-shell"
  copy_dotnet_bundle

  cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDisplayName</key>
	<string>$APP_NAME</string>
	<key>CFBundleExecutable</key>
	<string>$APP_NAME</string>
	<key>CFBundleIdentifier</key>
	<string>$BUNDLE_ID</string>
	<key>CFBundleName</key>
	<string>$APP_NAME</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>0.1.0</string>
	<key>CFBundleVersion</key>
	<string>1</string>
	<key>LSMinimumSystemVersion</key>
	<string>13.0</string>
	<key>NSDesktopFolderUsageDescription</key>
	<string>Acacia opens local project folders selected for editor testing.</string>
	<key>NSDocumentsFolderUsageDescription</key>
	<string>Acacia opens local project folders selected for editor testing.</string>
	<key>NSDownloadsFolderUsageDescription</key>
	<string>Acacia opens local project folders selected for editor testing.</string>
	<key>NSRemovableVolumesUsageDescription</key>
	<string>Acacia opens local project folders selected for editor testing.</string>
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
exec "\$(dirname "\${BASH_SOURCE[0]}")/acacia-editor-shell"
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
      DOTNET_CONFIG="Release"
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
require_tool dotnet

PLATFORM="$(host_platform)"
if [[ "$CLEAN" == "1" ]]; then
  clean_artifacts
fi
build_dotnet
build_rust

BIN="$(editor_binary)"
case "$PLATFORM" in
  macos)
    stage_macos_app "$BIN"
    printf 'editor app: %s\n' "$APP_DIR"
    ;;
  linux)
    printf 'editor binary: %s\n' "$BIN"
    ;;
esac
