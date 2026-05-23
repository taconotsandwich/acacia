#!/usr/bin/env bash
# W8 multiplayer-demo: launch the two-process demo.
#
# Usage:
#   ./run.sh           -- launches one server + one client, ~30s
#   ./run.sh server    -- server only
#   ./run.sh client    -- client only (dials 127.0.0.1:7777)
#
# Logs are tagged with role + thread id so they can be sorted into a
# single session timeline; combined output is what we paste into
# REPORT.md.

set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${HERE}/../.." && pwd)"

# Ensure the cdylib exists where the csproj copy target looks.
if [ ! -f "${ROOT}/target/debug/libacacia_net.so" ] \
    && [ ! -f "${ROOT}/target/debug/libacacia_net.dylib" ] \
    && [ ! -f "${ROOT}/target/debug/acacia_net.dll" ]; then
    echo "Building acacia-net cdylib (one-time)..." >&2
    (cd "${ROOT}" && cargo build --package acacia-net --features ffi)
fi

# Build once so both processes share the assembly.
dotnet build "${HERE}/MultiplayerDemo.csproj" --nologo -v:m

# LD_LIBRARY_PATH so DllImport("acacia_net") resolves even when the copy
# step (StageAcaciaNetCdylib in the csproj) does not fire -- this is the
# the design notes "things discovered" gotcha that
# `Acacia.Engine.Tests` papered over with a custom MSBuild target.
export LD_LIBRARY_PATH="${ROOT}/target/debug:${LD_LIBRARY_PATH:-}"

mode="${1:-both}"

case "$mode" in
    server)
        exec dotnet run --no-build --project "${HERE}/MultiplayerDemo.csproj" -- --server --port 7777
        ;;
    client)
        exec dotnet run --no-build --project "${HERE}/MultiplayerDemo.csproj" -- --client 127.0.0.1:7777
        ;;
    both)
        log_dir="${HERE}/logs"
        mkdir -p "${log_dir}"
        echo "Logs -> ${log_dir}/{server,client}.log" >&2
        dotnet run --no-build --project "${HERE}/MultiplayerDemo.csproj" -- --server --port 7777 \
            > "${log_dir}/server.log" 2>&1 &
        srv_pid=$!
        sleep 1
        dotnet run --no-build --project "${HERE}/MultiplayerDemo.csproj" -- --client 127.0.0.1:7777 \
            > "${log_dir}/client.log" 2>&1 &
        cli_pid=$!
        wait $srv_pid $cli_pid
        echo "===== server.log ====="
        cat "${log_dir}/server.log"
        echo "===== client.log ====="
        cat "${log_dir}/client.log"
        ;;
    *)
        echo "usage: $0 [server|client|both]" >&2
        exit 2
        ;;
esac
