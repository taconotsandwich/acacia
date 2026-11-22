# miri interpretation of the listed packages' unsafe suites
[private]
[group("host")]
[metadata("id=soundness.miri", "timeout=3600", "host=per-host", "needs=miri")]
soundness-miri:
    cargo run -p acacia-dev-formal --locked -- miri
