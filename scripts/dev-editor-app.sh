#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
APP_DIR="$ROOT_DIR/target/dev-app/acacia.app"
APP_NAME="acacia"
BUNDLE_ID="dev.acacia.editor"
PROFILE="debug"
DOTNET_CONFIG="Debug"
BUILD=1
LAUNCH=1
LAUNCH_MODE="exec"
PROJECT_PATH="${ACACIA_EDITOR_PROJECT:-$ROOT_DIR/samples/audio-core}"

usage() {
  cat <<'EOF'
Usage: scripts/dev-editor-app.sh [options]

Builds a local macOS editor bundle at target/dev-app/acacia.app.
The default launch mode runs the bundled executable directly from Bash so the
process has an app bundle identity for Computer Use while keeping the dev
shell's local file access.

Options:
  --project <path>  Project root to open through ACACIA_EDITOR_PROJECT.
  --no-build        Reuse the existing target/debug/acacia-editor-shell binary.
  --no-launch       Create or refresh the app bundle without launching it.
  --open            Launch via macOS open instead of direct executable launch.
  --release         Build and bundle target/release/acacia-editor-shell.
  -h, --help        Show this help.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --project)
      PROJECT_PATH="${2:?--project needs a path}"
      shift
      ;;
    --no-build)
      BUILD=0
      ;;
    --no-launch)
      LAUNCH=0
      ;;
    --open)
      LAUNCH_MODE="open"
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
      echo "unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
  shift
done

cd "$ROOT_DIR"

if [[ "$BUILD" == 1 ]]; then
  dotnet build "$ROOT_DIR/dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet
  dotnet build "$ROOT_DIR/dotnet/Acacia/Engine/Acacia.Engine.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet -p:AcaciaEditor=true
  dotnet build "$ROOT_DIR/dotnet/Acacia/Editor/Acacia.Editor.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet -p:AcaciaEditor=true
  dotnet build "$ROOT_DIR/dotnet/Acacia/FieldScanner/FieldScanner.csproj" -c "$DOTNET_CONFIG" --nologo -v quiet
  if [[ "$PROFILE" == "release" ]]; then
    cargo build -p acacia-editor-shell --release
  else
    cargo build -p acacia-editor-shell
  fi
fi

BIN="$ROOT_DIR/target/$PROFILE/acacia-editor-shell"
if [[ ! -x "$BIN" ]]; then
  echo "error: missing editor binary: $BIN" >&2
  echo "run without --no-build or build it first" >&2
  exit 1
fi

MACOS_DIR="$APP_DIR/Contents/MacOS"
RESOURCES_DIR="$APP_DIR/Contents/Resources"
DOTNET_BUNDLE_DIR="$APP_DIR/Contents/lib/dotnet"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR" "$DOTNET_BUNDLE_DIR"
ln -sf "$BIN" "$MACOS_DIR/acacia-editor-shell"
PROJECT_ENV="$(printf '%q' "$PROJECT_PATH")"

DOTNET_ENGINE_DIR="$ROOT_DIR/dotnet/Acacia/Engine/bin/$DOTNET_CONFIG/net10.0"
DOTNET_EDITOR_DIR="$ROOT_DIR/dotnet/Acacia/Editor/bin/$DOTNET_CONFIG/net10.0"
DOTNET_SOURCE_GENERATOR_DIR="$ROOT_DIR/dotnet/Acacia/SourceGenerator/bin/$DOTNET_CONFIG/netstandard2.0"
DOTNET_FIELD_SCANNER_DIR="$ROOT_DIR/dotnet/Acacia/FieldScanner/bin/$DOTNET_CONFIG/net10.0"
rm -rf "$DOTNET_BUNDLE_DIR"
mkdir -p "$DOTNET_BUNDLE_DIR"
cp "$DOTNET_ENGINE_DIR/Acacia.Engine.dll" "$DOTNET_BUNDLE_DIR/"
cp "$DOTNET_EDITOR_DIR/Acacia.Editor.dll" "$DOTNET_BUNDLE_DIR/"
cp "$DOTNET_EDITOR_DIR/Acacia.Editor.deps.json" "$DOTNET_BUNDLE_DIR/"
cp "$DOTNET_EDITOR_DIR/Acacia.Editor.runtimeconfig.json" "$DOTNET_BUNDLE_DIR/"
cp "$DOTNET_SOURCE_GENERATOR_DIR/Acacia.SourceGenerator.dll" "$DOTNET_BUNDLE_DIR/"
cp "$DOTNET_FIELD_SCANNER_DIR"/* "$DOTNET_BUNDLE_DIR/"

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

cat > "$MACOS_DIR/$APP_NAME" <<EOF
#!/usr/bin/env bash
set -euo pipefail
cd "$ROOT_DIR"
DEFAULT_ACACIA_EDITOR_PROJECT=$PROJECT_ENV
export ACACIA_EDITOR_PROJECT="\${ACACIA_EDITOR_PROJECT:-\$DEFAULT_ACACIA_EDITOR_PROJECT}"
exec "\$(dirname "\${BASH_SOURCE[0]}")/acacia-editor-shell"
EOF
chmod +x "$MACOS_DIR/$APP_NAME"

echo "bundle: $APP_DIR"
echo "bundle id: $BUNDLE_ID"
echo "project: $PROJECT_PATH"

if [[ "$LAUNCH" == 1 ]]; then
  LOG="$ROOT_DIR/target/dev-app/acacia.log"
  if [[ "$LAUNCH_MODE" == "open" ]]; then
    ACACIA_EDITOR_PROJECT="$PROJECT_PATH" open "$APP_DIR"
    echo "launched with open"
  else
    nohup env ACACIA_EDITOR_PROJECT="$PROJECT_PATH" "$MACOS_DIR/$APP_NAME" >"$LOG" 2>&1 < /dev/null &
    PID="$!"
    sleep 0.2
    if ! kill -0 "$PID" 2>/dev/null; then
      echo "error: acacia exited during launch" >&2
      echo "log: $LOG" >&2
      tail -n 40 "$LOG" >&2 || true
      exit 1
    fi
    echo "launched pid: $PID"
    echo "log: $LOG"
  fi
fi
