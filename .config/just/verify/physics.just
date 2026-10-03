# physics 3D API tests
[group("physics"), group("mac"), group("linux"), group("all")]
[metadata("id=physics.3d-api", "timeout=240", "kind=libtest")]
physics-3d-api:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-physics3d

# physics 3D FFI domain tests
[group("physics"), group("mac"), group("linux"), group("all")]
[metadata("id=physics.3d-ffi", "timeout=240", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
physics-3d-ffi:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-physics3d --no-default-features --features ffi --test ffi

# physics 2D API tests
[group("physics"), group("mac"), group("linux"), group("all")]
[metadata("id=physics.2d-api", "timeout=240", "kind=libtest")]
physics-2d-api:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-physics2d

# physics 2D FFI domain tests
[group("physics"), group("mac"), group("linux"), group("all")]
[metadata("id=physics.2d-ffi", "timeout=240", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
physics-2d-ffi:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-physics2d --no-default-features --features ffi --test ffi

# physics 3D rapier backend phase-gate tests
[group("physics"), group("mac"), group("linux"), group("all")]
[metadata("id=physics.3d-rapier", "timeout=300", "kind=libtest")]
physics-3d-rapier:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-physics3d-rapier

# physics 2D rapier backend phase-gate tests
[group("physics"), group("mac"), group("linux"), group("all")]
[metadata("id=physics.2d-rapier", "timeout=300", "kind=libtest")]
physics-2d-rapier:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-physics2d-rapier
