# Build in a normal worker, then submit its retained bundle to the UI tier.
[group("runs")]
ui *args:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    build=$(ci submit "$@" --deadline 7200 --output-mib 8192 --artifact target/acacia-dev/ui --command just ci _ui-build)
    producer=$(jq -r .id <<<"$build")
    printf 'UI build run: %s\n' "$producer" >&2
    ci wait "$producer" >/dev/null
    ci submit "$@" --tier ui --artifacts-from "$producer"

[private]
_ui-build:
    #!/usr/bin/env bash
    set -euo pipefail
    just vendor sources
    just bundle build full -- --release --target-platform fedora
    output=target/acacia-dev/ui
    mkdir -p "$output"
    cp -aL target/dev-bundle/acacia-fedora "$output/bundle"
    # Debug symbols are not needed by the separate runtime image.
    while IFS= read -r -d '' file; do
        if readelf -h "$file" >/dev/null 2>&1; then strip --strip-debug "$file"; fi
    done < <(find "$output/bundle" -type f -print0)
    tar -czf "$output/bundle.tar.gz" -C "$output" bundle
    rm -rf "$output/bundle"
    printf 'UI bundle archive: %s bytes\n' "$(stat -c %s "$output/bundle.tar.gz")"
    cp containers/kde/test-bundle.py "$output/driver.py"

[private]
_ui-test:
    #!/usr/bin/env bash
    set -euo pipefail
    acacia-kde-check
    exec python3 "${ACACIA_ARTIFACTS:?}/target/acacia-dev/ui/driver.py"
