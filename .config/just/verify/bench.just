# benchmark workloads build and run to their end
[private, group("bench")]
[metadata("id=bench.smoke", "timeout=14400", "host=dev-only-host", "resource=gpu")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/bench")]
bench-smoke:
    just bench smoke all

# instruction counts against this machine's baseline
[private, group("bench")]
[metadata("id=bench.gate-instructions", "timeout=7200", "host=linux-x86_64", "resource=gpu", "optional=true")]
[env("CARGO_TARGET_DIR", justfile_directory() / "target/acacia-dev/bench")]
bench-gate-instructions:
    just bench gate instructions --baseline main
