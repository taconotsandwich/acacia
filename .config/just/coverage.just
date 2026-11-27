# llvm-cov matches absolute paths, so the pattern starts at this checkout; a
# checkout under a test/ directory would otherwise ignore every file.
coverage-ignore := '^' + replace_regex(justfile_directory(), '[\\.+*?()|\[\]{}^$]', '\$0') + '(/.*)?(bindings/output/|crates/acacia-bindgen/|-derive/|/tests?/)'

# Collect rust or dotnet coverage; check enforces the floor, html and open render reports; --package selects Rust scope.
[group("quality")]
coverage *args: (local-ready "dotnet" "chrome-for-testing" "node" "jq" "pkgconf" "ffmpeg")
    #!/bin/sh
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} coverage "$0" "$@"; done
    . {{ quote(justfile_directory() / ".config/just/local-env") }}
    acacia_local_env {{ quote(justfile_directory()) }}
    action=all
    case "${1-}" in rust|dotnet|check|html|open) action=$1; shift ;; esac
    package=
    while [ "$#" -gt 0 ]; do
        case "$1" in
        --package) package=${2:?--package requires a package}; shift 2 ;;
        *) echo 'usage: just coverage [rust|dotnet|check|html|open] [--package NAME]' >&2; exit 2 ;;
        esac
    done
    case "$action" in
    dotnet|check) [ -z "$package" ] || { echo "--package does not apply to $action" >&2; exit 2; } ;;
    esac
    case "$action" in
    all|html|open) just verify::import-fixture-worker ;;
    esac
    case "$action" in
    dotnet) exec just _coverage-dotnet ;;
    esac
    just _coverage-rust "$package"
    case "$action" in
    all) just _coverage-dotnet ;;
    check) just _coverage-report --summary-only --fail-under-lines 66 ;;
    html|open) just _coverage-report --html --output-dir coverage/rust/html ;;
    esac
    if [ "$action" = open ]; then
        case "$(uname -s)" in Darwin) open coverage/rust/html/index.html ;; *) xdg-open coverage/rust/html/index.html ;; esac
    fi

[private]
_coverage-rust package:
    #!/bin/sh
    set -eu
    export CARGO_TARGET_DIR="$PWD/target/coverage"
    # Coverage reads no debuginfo.
    export CARGO_PROFILE_DEV_DEBUG=0
    mkdir -p coverage/rust
    cargo llvm-cov clean --workspace --locked
    # The acacia-build tests run the import worker beside their own executable,
    # as an install lays it out, so the built worker waits in the instrumented
    # tests' folder. Building it here could replace it under the steps that run
    # it, so the callers build it first.
    deps="$CARGO_TARGET_DIR/llvm-cov-target/debug/deps"
    mkdir -p "$deps"
    cp target/acacia-dev/import-fixture-worker/debug/acacia-import-worker "$deps/"
    if [ -n "$1" ]; then
        cargo llvm-cov --no-report --package "$1" --locked
    else
        cargo llvm-cov --no-report --workspace --locked
    fi
    just _coverage-report --lcov --output-path coverage/rust/lcov.info
    just _coverage-report --summary-only > coverage/rust/summary.txt
    cat coverage/rust/summary.txt

[private]
_coverage-dotnet:
    #!/bin/sh
    set -eu
    mkdir -p coverage/dotnet
    cargo build -p acacia-net --features script-bridge --locked
    for project in \
        dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj \
        dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj \
        dotnet/Acacia/Weaver/Tests/WeaverTests.csproj \
        dotnet/Acacia/Testing/Tests/Acacia.Testing.Tests.csproj
    do
        set -- test "$project" '--collect:XPlat Code Coverage' \
            --settings "$PWD/dotnet/coverlet.runsettings" \
            --results-directory "$PWD/coverage/dotnet"
        case "$project" in
            */Engine/Tests/*|*/Testing/Tests/*) set -- "$@" -p:AcaciaEditor=true ;;
        esac
        dotnet "$@"
    done

[private]
_coverage-report *args:
    @CARGO_TARGET_DIR="$PWD/target/coverage" cargo llvm-cov report --failure-mode all --ignore-filename-regex {{ quote(coverage-ignore) }} "$@" --locked
