#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
APP_DIR="$ROOT_DIR/target/dev-app/acacia-launcher.app"
APP_NAME="acacia-launcher"
BUNDLE_ID="dev.acacia.launcher"
PROFILE="debug"
BUILD=1
LAUNCH=1
LAUNCH_MODE="exec"

usage() {
  cat <<'EOF'
Usage: scripts/dev-launcher-app.sh [options]

Builds a local macOS launcher bundle at target/dev-app/acacia-launcher.app.

Options:
  --no-build        Reuse the existing target/debug/acacia-launcher binary.
  --no-launch       Create or refresh the app bundle without launching it.
  --open            Launch via macOS open instead of direct executable launch.
  --release         Build and bundle target/release/acacia-launcher.
  -h, --help        Show this help.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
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
  if [[ "$PROFILE" == "release" ]]; then
    cargo build -p acacia-launcher --release
  else
    cargo build -p acacia-launcher
  fi
fi

BIN="$ROOT_DIR/target/$PROFILE/acacia-launcher"
if [[ ! -x "$BIN" ]]; then
  echo "error: missing launcher binary: $BIN" >&2
  echo "run without --no-build or build it first" >&2
  exit 1
fi

MACOS_DIR="$APP_DIR/Contents/MacOS"
mkdir -p "$MACOS_DIR" "$APP_DIR/Contents/Resources"
ln -sf "$BIN" "$MACOS_DIR/acacia-launcher-bin"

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

cat > "$MACOS_DIR/$APP_NAME" <<EOF
#!/usr/bin/env bash
set -euo pipefail
cd "$ROOT_DIR"
exec "\$(dirname "\${BASH_SOURCE[0]}")/acacia-launcher-bin"
EOF
chmod +x "$MACOS_DIR/$APP_NAME"

echo "bundle: $APP_DIR"
echo "bundle id: $BUNDLE_ID"

if [[ "$LAUNCH" == 1 ]]; then
  LOG="$ROOT_DIR/target/dev-app/acacia-launcher.log"
  if [[ "$LAUNCH_MODE" == "open" ]]; then
    open "$APP_DIR"
    echo "launched with open"
  else
    nohup "$MACOS_DIR/$APP_NAME" >"$LOG" 2>&1 < /dev/null &
    PID="$!"
    sleep 0.2
    if ! kill -0 "$PID" 2>/dev/null; then
      echo "error: acacia-launcher exited during launch" >&2
      echo "log: $LOG" >&2
      tail -n 40 "$LOG" >&2 || true
      exit 1
    fi
    echo "launched pid: $PID"
    echo "log: $LOG"
  fi
fi
