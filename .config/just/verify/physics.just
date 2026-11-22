# physics 3D API tests
[private]
[group("physics"), group("host")]
[metadata("id=physics.3d-api", "timeout=240", "host=per-host", "kind=libtest")]
physics-3d-api:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-physics3d --locked

# physics 3D FFI domain tests
[private]
[group("physics"), group("host")]
[metadata("id=physics.3d-ffi", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
physics-3d-ffi:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-physics3d --no-default-features --features ffi --test integration --locked

# physics 2D API tests
[private]
[group("physics"), group("host")]
[metadata("id=physics.2d-api", "timeout=240", "host=per-host", "kind=libtest")]
physics-2d-api:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-physics2d --locked

# physics 2D FFI domain tests
[private]
[group("physics"), group("host")]
[metadata("id=physics.2d-ffi", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
physics-2d-ffi:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-physics2d --no-default-features --features ffi --test integration --locked

# physics 3D rapier backend phase-gate tests
[private]
[group("physics"), group("any")]
[metadata("id=physics.3d-rapier", "timeout=300", "host=any", "kind=libtest")]
physics-3d-rapier:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-physics3d-rapier --locked

# physics 2D rapier backend phase-gate tests
[private]
[group("physics"), group("any")]
[metadata("id=physics.2d-rapier", "timeout=300", "host=any", "kind=libtest")]
physics-2d-rapier:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-physics2d-rapier --locked
