# tilemap visible range tests
[private]
[group("tilemap"), group("host")]
[metadata("id=tilemap.visible-range", "timeout=660", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-visible-range:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --lib visible_range --locked

# tilemap frame prep tests
[private]
[group("tilemap"), group("host")]
[metadata("id=tilemap.frame-prep", "timeout=180", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-frame-prep:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --lib frame_prep --locked

# tilemap isometric picking tests
[private]
[group("tilemap"), group("host")]
[metadata("id=tilemap.isometric-picking", "timeout=180", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-isometric-picking:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --lib isometric_cell_from_local_picks_the_containing_diamond --locked

# tilemap end-to-end viewport tests
[private]
[group("tilemap"), group("host")]
[metadata("id=tilemap.viewport-end-to-end", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-viewport-end-to-end:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --test integration --features render --locked -- end_to_end::

# tilemap collision integration tests
[private]
[group("tilemap"), group("host")]
[metadata("id=tilemap.collision-integration", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-collision-integration:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --test integration --features physics-2d --locked -- collision_integration::

# tilemap collision invalidation tests
[private]
[group("tilemap"), group("host")]
[metadata("id=tilemap.collision-invalidation", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-collision-invalidation:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --test integration --features physics-2d --locked -- collision_invalidation::

# tilemap shader parse tests
[private]
[group("tilemap"), group("host")]
[metadata("id=tilemap.shader-parse", "timeout=180", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-shader-parse:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --test integration --features shader-authoring --locked -- shader_parse::

# Tilemap3D cells, orientations, coordinates and assets
[private]
[group("tilemap"), group("host")]
[metadata("id=tilemap.tilemap3d", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-tilemap3d:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --lib --features render-3d,physics-3d,navigation-3d --locked -- tilemap3d::

# Tilemap3D node files hydrating their cells from the data asset
[private]
[group("tilemap"), group("host")]
[metadata("id=tilemap.tilemap3d-node", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-tilemap3d-node:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --test integration --features tilemap3d,authoring --locked -- tilemap3d::

# Tilemap3D chunk colliders under rapier
[private]
[group("tilemap"), group("host")]
[metadata("id=tilemap.tilemap3d-collision", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-tilemap3d-collision:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --test integration --features physics-3d --locked -- tilemap3d_collision::

# Tilemap3D scripting FFI and the TileData3D codec
[private]
[group("tilemap"), group("host")]
[metadata("id=tilemap.tilemap3d-ffi", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-tilemap3d-ffi:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --test integration --features ffi,tilemap3d --locked -- tilemap3d_ffi::
