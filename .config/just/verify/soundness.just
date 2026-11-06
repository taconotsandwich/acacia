# miri interpretation of the script dispatch suites
[group("host")]
[metadata("id=soundness.miri-script-rs", "timeout=3600", "host=per-host")]
soundness-miri-script-rs:
    cargo run -p acacia-dev-formal -- miri
