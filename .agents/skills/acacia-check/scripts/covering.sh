#!/usr/bin/env bash
# Checks the steps that cover the crates changed since a base revision.
#   covering.sh [base] [tier...]
# The base defaults to main. Each changed crate, uncommitted and untracked
# files included, becomes an --only filter. Changes outside crates/ need
# filters chosen by hand.
# Every run also checks the engine package contract
# (fast.engine-package-sync) whenever its tier is selected: it is the one
# step that sees which packages every crate and every step reaches, so a
# change anywhere can break it.
# Every platform builds bare metal: the script runs just check here. No
# tiers selects the Linux tiers on Linux and every platform tier elsewhere;
# steps whose host gates don't hold on this machine are left out.
set -euo pipefail
base=${1:-main}
(($#)) && shift
root=$(git rev-parse --show-toplevel)
cd "$root"
mapfile -t crates < <(
    { git diff --name-only "$base"...HEAD; git diff --name-only HEAD; git ls-files --others --exclude-standard; } |
        sed -n 's#^crates/\([^/]*\)/.*#\1#p' | sort -u
)
((${#crates[@]})) || echo "covering.sh: no crate changed since $base; choose --only filters by hand" >&2
only=()
for crate in "${crates[@]}"; do only+=(--only "$crate"); done
tiers=("$@")
case "$(uname -s)" in
Linux) ((${#tiers[@]})) || tiers=(any any-dev-only-host host dev-only-host linux web no-std) ;;
*) ((${#tiers[@]})) || tiers=(any any-dev-only-host host dev-only-host macos windows web no-std) ;;
esac
for tier in "${tiers[@]}"; do
    case $tier in
    fast | any-dev-only-host) only+=(--only fast.engine-package-sync) && break ;;
    esac
done
((${#only[@]})) || exit 2
exec just --justfile "$root/justfile" check "${tiers[@]}" "${only[@]}" --keep-going
