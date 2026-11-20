# Stands for `cargo test --no-run --message-format=json` over the build of
# $1: reports its test executable, the shared dependency, and the uplifted
# bin. With `compiling` it then starts compiling, as cargo does when a step
# stopped before its build was done, and reports one more executable only
# once that is done. With `waits` it waits, as for a lock, until stopped.
debug=$RUN_STEPS_STATE/target/debug
echo "list $1" >>"$RUN_STEPS_STATE/order"
artifact() {
    path=$2
    if [ "${RUN_STEPS_WINDOWS_PATHS-0}" = 1 ]; then
        if command -v cygpath >/dev/null 2>&1; then
            path=$(cygpath -aw "$path")
        else
            path=$(printf '%s' "$path" | tr '/' '\\')
        fi
    fi
    jq --binary -nc --argjson test "$1" --arg path "$path" \
        '{reason: "compiler-artifact", profile: {test: $test}, filenames: [$path], fresh: true}'
}
artifact false "$debug/deps/libshared.rlib"
artifact true "$debug/deps/$1-0123"
artifact true "$debug/$1"
case "${2-}" in
compiling)
    echo "   Compiling $1 v0.1.0" >&2
    sleep 30
    artifact true "$debug/deps/$1-late"
    ;;
waits)
    sleep 60 &
    echo $! >"$RUN_STEPS_STATE/sleep.tmp"
    echo $$ >"$RUN_STEPS_STATE/list.tmp"
    mv "$RUN_STEPS_STATE/sleep.tmp" "$RUN_STEPS_STATE/sleep.pid"
    mv "$RUN_STEPS_STATE/list.tmp" "$RUN_STEPS_STATE/list.pid"
    wait
    ;;
esac
printf '{"reason":"build-finished","success":true}\n'
