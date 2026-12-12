#!/usr/bin/env bash
# Checks the steps that cover the changes since a base revision.
#   covering.sh [base] [tier...]
# The base defaults to main. Every changed path, uncommitted and untracked
# files included, becomes a --covering filter: the steps that build or test
# the workspace member holding it, or a member that depends on it directly,
# and the steps that build a C# project holding it. The check names each
# path no member or C# project holds (recipes, containers, scripts, other
# root files), and each whose C# projects no step builds; choose the steps
# that check those by hand.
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
mapfile -d '' -t paths < <(
    {
        git diff -z --name-only "$base"...HEAD
        git diff -z --name-only HEAD
        git ls-files -z --others --exclude-standard
    } | sort -zu
)
((${#paths[@]})) || echo "covering.sh: nothing changed since $base" >&2
filters=()
for path in "${paths[@]}"; do filters+=(--covering "$path"); done
tiers=("$@")
case "$(uname -s)" in
Linux) ((${#tiers[@]})) || tiers=(any any-dev-only-host host dev-only-host linux web no-std) ;;
*) ((${#tiers[@]})) || tiers=(any any-dev-only-host host dev-only-host macos windows web no-std) ;;
esac
for tier in "${tiers[@]}"; do
    case $tier in
    fast | any-dev-only-host) filters+=(--only fast.engine-package-sync) && break ;;
    esac
done
((${#filters[@]})) || exit 2
exec just --justfile "$root/justfile" check "${tiers[@]}" "${filters[@]}" --keep-going
