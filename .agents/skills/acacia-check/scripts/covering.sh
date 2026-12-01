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
# On Linux the covering check runs on the shared CI: the script submits one
# run from the current worktree's files and prints the run's spec. No tiers
# selects the CI's default Linux tiers. Every session on the machine shares
# the run list, so the run is named after the branch:
# <branch>-<UTC time>-<random>.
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
case "$(uname -s)" in
Linux)
    slug=$(git rev-parse --abbrev-ref HEAD | tr '[:upper:]' '[:lower:]' | tr -cs 'a-z0-9' '-' | sed 's/^-//' | cut -c1-36)
    name=${slug%-}-$(date -u +%Y%m%d-%H%M%S)-$(tr -d - </proc/sys/kernel/random/uuid | cut -c1-6)
    exec just --justfile "$root/justfile" ci submit --root "$root" --source worktree --name "$name" \
        --command just check "${tiers[@]}" "${only[@]}" --keep-going --log-dir /output/steps-0
    ;;
*)
    exec just --justfile "$root/justfile" check "${tiers[@]}" "${only[@]}" --keep-going
    ;;
esac
