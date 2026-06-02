#!/usr/bin/env bash
# Unified code-coverage runner for the acacia workspace.
#
# Measures structural (line/region) coverage for the Rust workspace
# (cargo-llvm-cov) and the C# test projects (coverlet), then writes reports
# under ./coverage. This is REPORT-ONLY: it never fails because coverage is
# low. Its job is to show which code the tests actually exercise.
set -euo pipefail

# Resolve repo root from this script's location (<root>/scripts/coverage.sh).
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT_DIR"

COVERAGE_DIR="$ROOT_DIR/coverage"
RUST_OUT="$COVERAGE_DIR/rust"
DOTNET_OUT="$COVERAGE_DIR/dotnet"

RUN_RUST=1
RUN_DOTNET=1
EMIT_HTML=0
OPEN_HTML=0
RUST_PACKAGE=""

usage() {
  cat <<'EOF'
Usage: scripts/coverage.sh [options]

Measures test coverage for the Rust workspace and the C# test projects.
Report-only: this script never fails because coverage is low.

Options:
  --rust-only        Only run Rust (cargo-llvm-cov) coverage.
  --dotnet-only      Only run C# (coverlet) coverage.
  -p, --package <c>  Limit Rust coverage to one crate (e.g. acacia-node).
  --html             Also emit an HTML report (Rust) for local browsing.
  --open             Open the Rust HTML report when done (implies --html).
  -h, --help         Show this help.

Output:
  coverage/rust/lcov.info                      lcov report (Rust)
  coverage/rust/summary.txt                    per-file summary (Rust)
  coverage/rust/html/index.html                HTML report (Rust, with --html)
  coverage/dotnet/**/coverage.cobertura.xml    Cobertura reports (C#)
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --rust-only) RUN_DOTNET=0 ;;
    --dotnet-only) RUN_RUST=0 ;;
    -p|--package) RUST_PACKAGE="${2:?--package needs a crate name}"; shift ;;
    --html) EMIT_HTML=1 ;;
    --open) EMIT_HTML=1; OPEN_HTML=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

# Files excluded from product coverage: generated FFI bindings, the bindgen
# crate, proc-macro crates, and test code itself.
IGNORE_REGEX='(bindings/output/|crates/acacia-bindgen/|-derive/|/tests?/)'

log() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }

run_rust() {
  if ! command -v cargo-llvm-cov >/dev/null 2>&1; then
    echo "error: cargo-llvm-cov not found." >&2
    echo "install it with: cargo install cargo-llvm-cov --locked" >&2
    exit 1
  fi
  log "Rust coverage (cargo-llvm-cov)"
  mkdir -p "$RUST_OUT"

  local scope=(--workspace)
  if [[ -n "$RUST_PACKAGE" ]]; then
    scope=(--package "$RUST_PACKAGE")
  fi

  # Collect coverage once (runs the tests), then render multiple report shapes
  # from the same profiling data.
  cargo llvm-cov clean --workspace
  cargo llvm-cov --no-report "${scope[@]}"

  cargo llvm-cov report \
    --ignore-filename-regex "$IGNORE_REGEX" \
    --lcov --output-path "$RUST_OUT/lcov.info"

  cargo llvm-cov report \
    --ignore-filename-regex "$IGNORE_REGEX" \
    --summary-only | tee "$RUST_OUT/summary.txt"

  if [[ "$EMIT_HTML" == 1 ]]; then
    cargo llvm-cov report \
      --ignore-filename-regex "$IGNORE_REGEX" \
      --html --output-dir "$RUST_OUT/html"
    echo "HTML report: $RUST_OUT/html/index.html"
  fi
}

run_dotnet() {
  if ! command -v dotnet >/dev/null 2>&1; then
    echo "error: dotnet not found." >&2
    exit 1
  fi
  log "C# coverage (coverlet)"
  mkdir -p "$DOTNET_OUT"

  # Acacia.Engine.Tests resolves [DllImport("acacia_net")] at runtime; build the
  # cdylib first so those FFI-backed tests run instead of self-skipping.
  log "Building acacia-net cdylib (ffi feature) for C# FFI tests"
  cargo build -p acacia-net --features ffi

  local projects=(
    "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj"
    "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj"
    "dotnet/Acacia/FieldScanner/Tests/ScannerTests.csproj"
  )
  for proj in "${projects[@]}"; do
    log "dotnet test: $proj"
    dotnet test "$proj" \
      --collect:"XPlat Code Coverage" \
      --settings "$ROOT_DIR/dotnet/coverlet.runsettings" \
      --results-directory "$DOTNET_OUT"
  done
  echo "Cobertura reports under: $DOTNET_OUT"
}

mkdir -p "$COVERAGE_DIR"

if [[ "$RUN_RUST" == 1 ]]; then run_rust; fi
if [[ "$RUN_DOTNET" == 1 ]]; then run_dotnet; fi

if [[ "$OPEN_HTML" == 1 && -f "$RUST_OUT/html/index.html" ]]; then
  if command -v xdg-open >/dev/null 2>&1; then
    xdg-open "$RUST_OUT/html/index.html" >/dev/null 2>&1 || true
  elif command -v open >/dev/null 2>&1; then
    open "$RUST_OUT/html/index.html" || true
  fi
fi

log "Coverage complete. Reports in: $COVERAGE_DIR"
