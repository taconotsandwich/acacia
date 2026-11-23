#!/usr/bin/env bash
# Checks the steps that cover the crates changed since a base revision.
#   covering.sh [base] [tier...]
# The base defaults to main. Each changed crate, uncommitted and untracked
# files included, becomes an --only filter. Changes outside crates/ need
# filters chosen by hand.
# Linux never builds bare metal: the script submits one run to the shared CI
# from the current worktree's files and prints the run's spec. No tiers
# selects the CI's default Linux tiers.
# macOS and Windows build bare metal: the script runs just check here. No
# tiers selects every platform tier; steps whose host gates don't hold on
# this machine are left out.
set -euo pipefail
base=${1:-main}
(($#)) && shift
root=$(git rev-parse --show-toplevel)
cd "$root"
mapfile -t crates < <(
    { git diff --name-only "$base"...HEAD; git diff --name-only HEAD; git ls-files --others --exclude-standard; } |
        sed -n 's#^crates/\([^/]*\)/.*#\1#p' | sort -u
)
((${#crates[@]})) || { echo "covering.sh: no crate changed since $base; choose --only filters by hand" >&2; exit 2; }
only=()
for crate in "${crates[@]}"; do only+=(--only "$crate"); done
tiers=("$@")
case "$(uname -s)" in
Linux)
    ((${#tiers[@]})) || tiers=(any host dev-only-host linux web no-std)
    exec just --justfile "$root/justfile" ci submit --root "$root" --source worktree \
        --command just check "${tiers[@]}" "${only[@]}" --keep-going --log-dir /output/steps-0
    ;;
*)
    ((${#tiers[@]})) || tiers=(any host dev-only-host macos windows web no-std)
    exec just --justfile "$root/justfile" check "${tiers[@]}" "${only[@]}" --keep-going
    ;;
esac
