# llvm-cov matches absolute paths, so the pattern starts at this checkout; a
# checkout under a test/ directory would otherwise ignore every file.
coverage-ignore := '^' + replace_regex(justfile_directory(), '[\\.+*?()|\[\]{}^$]', '\$0') + '(/.*)?(bindings/output/|crates/acacia-bindgen/|-derive/|/tests?/)'

# Collect the default Rust and C# reports.
coverage: verify::import-fixture-worker coverage-rust coverage-dotnet

# Measure the workspace, or a single Rust package.
coverage-rust package="":
    #!/bin/sh
    set -eu
    export CARGO_TARGET_DIR="$PWD/target/coverage"
    # Coverage reads no debuginfo. Without it, and on Linux without the static
    # symbol table, the acceptance tests that capture their own binary fit the
    # executable cap, as the fixtures do.
    export CARGO_PROFILE_DEV_DEBUG=0
    case "$(uname -s)" in Linux) export CARGO_PROFILE_DEV_STRIP=symbols ;; esac
    mkdir -p coverage/rust
    cargo llvm-cov clean --workspace
    # The acacia-build tests run the import worker beside their own executable,
    # as an install lays it out, so the built worker waits in the instrumented
    # tests' folder. Building it here could replace it under the steps that run
    # it, so the callers build it first.
    deps="$CARGO_TARGET_DIR/llvm-cov-target/debug/deps"
    mkdir -p "$deps"
    cp target/acacia-dev/import-fixture-worker/debug/acacia-import-worker "$deps/"
    if [ -n "$1" ]; then
        cargo llvm-cov --no-report --package "$1"
    else
        cargo llvm-cov --no-report --workspace
    fi
    just _coverage-report --lcov --output-path coverage/rust/lcov.info
    just _coverage-report --summary-only > coverage/rust/summary.txt
    cat coverage/rust/summary.txt

# Enforce the whole-workspace line-coverage floor.
coverage-check: coverage-rust
    @just _coverage-report --summary-only --fail-under-lines 66

# Measure Rust coverage and render an HTML report.
coverage-html package="": verify::import-fixture-worker (coverage-rust package)
    @just _coverage-report --html --output-dir coverage/rust/html

# Measure Rust coverage and open the HTML report.
coverage-open package="": (coverage-html package)
    @case "$(uname -s)" in Darwin) open coverage/rust/html/index.html ;; *) xdg-open coverage/rust/html/index.html ;; esac

# Collect the four managed test projects' Cobertura reports.
coverage-dotnet:
    #!/bin/sh
    set -eu
    mkdir -p coverage/dotnet
    cargo build -p acacia-net --features ffi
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
    @CARGO_TARGET_DIR="$PWD/target/coverage" cargo llvm-cov report --failure-mode all --ignore-filename-regex {{ quote(coverage-ignore) }} "$@"
