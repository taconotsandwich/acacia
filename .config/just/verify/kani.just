# bounded activity, tags, layers and editor proofs
[group("quality"), group("general")]
[metadata("id=kani.classification", "timeout=14400", "host=any")]
kani-classification:
    rm -f target/verification/kani/classification.json
    cargo run -p acacia-dev-formal -- kani
