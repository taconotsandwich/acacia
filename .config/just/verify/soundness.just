# miri interpretation of the script dispatch suites
[group("general")]
[metadata("id=soundness.miri-script-rs", "timeout=3600", "host=any")]
soundness-miri-script-rs:
    cargo run -p acacia-dev-formal -- miri
