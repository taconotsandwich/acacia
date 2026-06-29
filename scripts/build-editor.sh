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
ENGINE_PACKAGES="full"
BUILD_PLAN_FILE=""
ACACIA_ENGINE_PACKAGE_DEFINES=""
ACACIA_EDITOR_PACKAGE_MANIFEST=""
ACACIA_EDITOR_CARGO_FEATURES=""

usage() {
  cat <<'EOF'
Usage: scripts/build-editor.sh [options]

Builds the Acacia editor for Fedora, Ubuntu, SteamOS, or Apple Silicon macOS.
macOS stages target/dev-app/acacia.app. Linux builds the native editor binary.

Options:
  --clean                         Clean editor build artifacts before building.
  --release                       Build release artifacts.
  --engine-packages <selection>   Editor package profile or comma-separated package ids. Defaults to full.
  -h, --help                      Show this help.
EOF
}

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

require_tool() {
  command -v "$1" > /dev/null 2>&1 || die "$1 is required"
}

msbuild_property_value() {
  local value=$1
  printf '%s\n' "${value//;/%3B}"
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
  local package_property=()
  if [[ -n "$ACACIA_ENGINE_PACKAGE_DEFINES" ]]; then
    package_property=(-p:AcaciaEnginePackageDefines="$(msbuild_property_value "$ACACIA_ENGINE_PACKAGE_DEFINES")")
  fi

  dotnet build "$ROOT_DIR/dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet
  dotnet build "$ROOT_DIR/dotnet/Acacia/Engine/Acacia.Engine.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet -p:AcaciaEditor=true "${package_property[@]}"
  dotnet build "$ROOT_DIR/dotnet/Acacia/Editor/Acacia.Editor.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet -p:AcaciaEditor=true "${package_property[@]}"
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
  local cargo_args=(build -p acacia-editor-shell --no-default-features)
  if [[ "$PROFILE" == "release" ]]; then
    cargo_args+=(--release)
  fi
  if [[ -n "$ACACIA_EDITOR_CARGO_FEATURES" ]]; then
    cargo_args+=(--features "$ACACIA_EDITOR_CARGO_FEATURES")
  fi
  cargo "${cargo_args[@]}"
}

prepare_editor_build_plan() {
  local plan_dir="$ROOT_DIR/target/editor-build-plan/$PROFILE"
  BUILD_PLAN_FILE="$plan_dir/plan.env"
  ACACIA_EDITOR_PACKAGE_MANIFEST="$plan_dir/editor-package-build.json"

  mkdir -p "$plan_dir"
  cargo run -p acacia-dev -- editor-build-plan --engine-packages "$ENGINE_PACKAGES" --manifest-out "$ACACIA_EDITOR_PACKAGE_MANIFEST" --format shell > "$BUILD_PLAN_FILE"

  while IFS='=' read -r key value; do
    case "$key" in
      managed_defines)
        ACACIA_ENGINE_PACKAGE_DEFINES="$value"
        ;;
      manifest_path)
        ACACIA_EDITOR_PACKAGE_MANIFEST="$value"
        ;;
      cargo_features)
        ACACIA_EDITOR_CARGO_FEATURES="$value"
        ;;
    esac
  done < "$BUILD_PLAN_FILE"

  [[ -n "$ACACIA_EDITOR_PACKAGE_MANIFEST" ]] || die "editor package build manifest path was not produced"
  [[ -f "$ACACIA_EDITOR_PACKAGE_MANIFEST" ]] || die "editor package build manifest was not written: $ACACIA_EDITOR_PACKAGE_MANIFEST"
}

clean_artifacts() {
  rm -rf "$APP_DIR"
  clean_dotnet
  clean_rust
}

editor_binary() {
  printf '%s\n' "${CARGO_TARGET_DIR:-$ROOT_DIR/target}/$PROFILE/acacia-editor-shell"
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

stage_editor_package_manifest() {
  local resources_dir=$1

  mkdir -p "$resources_dir"
  cp "$ACACIA_EDITOR_PACKAGE_MANIFEST" "$resources_dir/editor-package-build.json"
}

stage_macos_app() {
  local bin=$1
  local macos_dir="$APP_DIR/Contents/MacOS"
  local resources_dir="$APP_DIR/Contents/Resources"

  [[ -x "$bin" ]] || die "missing editor binary: $bin"

  mkdir -p "$macos_dir" "$resources_dir"
  ln -sf "$bin" "$macos_dir/acacia-editor-shell"
  copy_dotnet_bundle
  stage_editor_package_manifest "$resources_dir"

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
export ACACIA_EDITOR_PACKAGE_MANIFEST="\$(dirname "\${BASH_SOURCE[0]}")/../Resources/editor-package-build.json"
exec "\$(dirname "\${BASH_SOURCE[0]}")/acacia-editor-shell"
EOF
  chmod +x "$macos_dir/$APP_NAME"
}

stage_linux_editor_artifacts() {
  local bin=$1
  local bin_dir
  bin_dir="$(dirname "$bin")"

  stage_editor_package_manifest "$bin_dir"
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
    --engine-packages)
      shift
      [[ $# -gt 0 ]] || die "--engine-packages requires a value"
      ENGINE_PACKAGES="$1"
      ;;
    --engine-packages=*)
      ENGINE_PACKAGES="${1#--engine-packages=}"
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
prepare_editor_build_plan
build_dotnet
build_rust

BIN="$(editor_binary)"
case "$PLATFORM" in
  macos)
    stage_macos_app "$BIN"
    printf 'editor app: %s\n' "$APP_DIR"
    ;;
  linux)
    stage_linux_editor_artifacts "$BIN"
    printf 'editor binary: %s\n' "$BIN"
    ;;
esac
