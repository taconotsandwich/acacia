# physics 3D API tests
[private, group("physics")]
[metadata("id=physics.3d-api", "timeout=240", "host=per-host", "kind=libtest")]
physics-3d-api:
    cargo test -p acacia-physics3d --locked --no-fail-fast

# physics 2D API tests
[private, group("physics")]
[metadata("id=physics.2d-api", "timeout=240", "host=per-host", "kind=libtest")]
physics-2d-api:
    cargo test -p acacia-physics2d --locked --no-fail-fast

# physics 3D rapier backend phase-gate tests
[private, group("physics")]
[metadata("id=physics.3d-rapier", "timeout=300", "host=any", "kind=libtest")]
physics-3d-rapier:
    cargo test -p acacia-physics3d-rapier --locked --no-fail-fast

# physics 2D rapier backend phase-gate tests
[private, group("physics")]
[metadata("id=physics.2d-rapier", "timeout=300", "host=any", "kind=libtest")]
physics-2d-rapier:
    cargo test -p acacia-physics2d-rapier --locked --no-fail-fast
