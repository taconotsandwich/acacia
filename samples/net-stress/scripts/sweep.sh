#!/usr/bin/env bash
# Run the full N x K x condition sweep.
#
# Usage:
#   scripts/sweep.sh                     # default sweep, condition=pristine
#   scripts/sweep.sh typical             # named condition (the operator is
#                                        # responsible for the netem rule)
#   N_LIST="1 8" K_LIST="50 200" scripts/sweep.sh harsh
#
# Requires: cargo build --release done.
#
# Output: results/run_n<N>_k<K>_<cond>.md per configuration, plus
# results/summary_n<N>_k<K>_<cond>.json. Numbers are aggregated into
# RESULTS.md by hand (or by `scripts/aggregate.py`).

set -euo pipefail

cd "$(dirname "$0")/.."

CONDITION="${1:-pristine}"
N_LIST="${N_LIST:-1 8 16 32}"
K_LIST="${K_LIST:-50 200 500}"
DURATION="${DURATION:-15}"
TICK_HZ="${TICK_HZ:-30}"
PING_HZ="${PING_HZ:-10}"

BIN="./target/release/net-stress"

if [[ ! -x "$BIN" ]]; then
    echo "missing $BIN -- run: cargo build --release" >&2
    exit 1
fi

mkdir -p results

echo "sweep: condition=$CONDITION N=$N_LIST K=$K_LIST duration=${DURATION}s tick=${TICK_HZ}Hz"
echo ""

for N in $N_LIST; do
    for K in $K_LIST; do
        TAG="n${N}_k${K}_${CONDITION}"
        OUT="results/run_${TAG}.md"
        echo "+++ run: $TAG -> $OUT"
        "$BIN" --mode harness \
               --n "$N" --k "$K" \
               --tick-hz "$TICK_HZ" --ping-hz "$PING_HZ" \
               --duration "$DURATION" \
               --condition "$CONDITION" \
               --out-dir results \
               > "$OUT"
        # Quick line for the operator.
        grep RUN_KV "$OUT" || true
    done
done

echo ""
echo "done. see results/*.md and results/summary_*.json"
