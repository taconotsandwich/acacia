# miri interpretation of the listed packages' unsafe suites
[group("host")]
[metadata("id=soundness.miri", "timeout=3600", "host=per-host")]
soundness-miri:
    cargo run -p acacia-dev-formal -- miri
