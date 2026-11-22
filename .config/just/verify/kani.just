# bounded activity, tags, layers and editor proofs
[private, group("quality")]
[metadata("id=kani.classification", "timeout=14400", "host=dev-only-host", "needs=kani")]
kani-classification:
    rm -f target/verification/kani/classification.json
    cargo run -p acacia-dev-formal --locked -- kani
