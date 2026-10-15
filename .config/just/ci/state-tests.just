[private]
_test-state:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    export CI_STATE_FIXTURE=$temporary
    reject() { if "$@" >"$temporary/rejected.log" 2>&1; then die "unexpected success: $*"; fi; }
    check() { "$@" >/dev/null || die "state assertion failed: $*"; }
    destination=$temporary/record.json
    printf '{"previous":true}\n' >"$destination"
    for data in '' '{} {}' '{"partial":'; do
        reject atomic "$destination" <<<"$data"
        check jq -e '.previous == true' "$destination"
    done
    reject atomic "$destination" bash -c 'echo "{}"; exit 1'
    check jq -e '.previous == true' "$destination"
    atomic "$destination" jq -n '{next:true}'
    check jq -e '.next == true' "$destination"
    mkdir "$temporary/files" "$temporary/bin"
    printf proof >"$temporary/files/artifact"
    printf tail >"$temporary/files/z-last"
    for operation in find sha256sum stat sort; do
        executable=$(command -v "$operation")
        printf '#!/usr/bin/env bash\nif [[ $CI_STATE_FAULT == %q ]]; then echo injected >&2; exit 1; fi\nexec %q "$@"\n' "$operation" "$executable" >"$temporary/bin/$operation"
        chmod +x "$temporary/bin/$operation"
    done
    export PATH="$temporary/bin:$PATH" CI_STATE_FAULT=none
    inventory "$temporary/files" >"$temporary/good"
    check test "$(wc -l <"$temporary/good")" -eq 2
    for CI_STATE_FAULT in find sha256sum stat sort; do
        reject inventory "$temporary/files"
        # Also exercise the caller context where Bash disables errexit.
        if files=$(inventory "$temporary/files" | jq -s .); then die "partial inventory accepted: $CI_STATE_FAULT"; fi
    done
    CI_STATE_FAULT=none
    rm "$temporary/files/artifact"
    ln -s z-last "$temporary/files/artifact"
    reject inventory "$temporary/files"
