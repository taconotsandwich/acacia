# physics 3D API tests
[private]
[group("physics")]
[metadata("id=physics.3d-api", "timeout=240", "host=per-host", "kind=libtest")]
physics-3d-api:
    cargo test -p acacia-physics3d --locked

# physics 3D FFI domain tests
[private]
[group("physics")]
[metadata("id=physics.3d-ffi", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
physics-3d-ffi:
    cargo nextest run -p acacia-physics3d --no-default-features --features ffi --test integration --locked

# physics 2D API tests
[private]
[group("physics")]
[metadata("id=physics.2d-api", "timeout=240", "host=per-host", "kind=libtest")]
physics-2d-api:
    cargo test -p acacia-physics2d --locked

# physics 2D FFI domain tests
[private]
[group("physics")]
[metadata("id=physics.2d-ffi", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
physics-2d-ffi:
    cargo nextest run -p acacia-physics2d --no-default-features --features ffi --test integration --locked

# physics 3D rapier backend phase-gate tests
[private]
[group("physics")]
[metadata("id=physics.3d-rapier", "timeout=300", "host=any", "kind=libtest")]
physics-3d-rapier:
    cargo test -p acacia-physics3d-rapier --locked

# physics 2D rapier backend phase-gate tests
[private]
[group("physics")]
[metadata("id=physics.2d-rapier", "timeout=300", "host=any", "kind=libtest")]
physics-2d-rapier:
    cargo test -p acacia-physics2d-rapier --locked
