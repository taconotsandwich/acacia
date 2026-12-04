# tilemap visible range tests
[private, group("tilemap")]
[metadata("id=tilemap.visible-range", "timeout=660", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-visible-range:
    cargo nextest run --no-fail-fast -p acacia-tilemap --lib visible_range --locked

# tilemap frame prep tests
[private, group("tilemap")]
[metadata("id=tilemap.frame-prep", "timeout=180", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-frame-prep:
    cargo nextest run --no-fail-fast -p acacia-tilemap --lib frame_prep --locked

# tilemap isometric picking tests
[private, group("tilemap")]
[metadata("id=tilemap.isometric-picking", "timeout=180", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-isometric-picking:
    cargo nextest run --no-fail-fast -p acacia-tilemap --lib isometric_cell_from_local_picks_the_containing_diamond --locked

# tilemap end-to-end viewport tests
[private, group("tilemap")]
[metadata("id=tilemap.viewport-end-to-end", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-viewport-end-to-end:
    cargo nextest run --no-fail-fast -p acacia-tilemap --test integration --features render --locked -- end_to_end::

# tilemap collision integration tests
[private, group("tilemap")]
[metadata("id=tilemap.collision-integration", "timeout=240", "host=dev-only-host", "resource=acacia-acceptance-bin", "kind=nextest", "needs=cargo-nextest", "packages=acacia-tilemap,acacia-physics2d")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-collision-integration:
    cargo nextest run --no-fail-fast -p acacia-acceptance --test integration --no-default-features --features acacia-tilemap,acacia-physics2d --locked -- tilemap_physics2d::

# tilemap collision invalidation tests
[private, group("tilemap")]
[metadata("id=tilemap.collision-invalidation", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest", "packages=acacia-physics2d")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-collision-invalidation:
    cargo nextest run --no-fail-fast -p acacia-tilemap --no-default-features --features physics-2d --locked -- collision

# tilemap shader parse tests
[private, group("tilemap")]
[metadata("id=tilemap.shader-parse", "timeout=180", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-shader-parse:
    cargo nextest run --no-fail-fast -p acacia-tilemap --test integration --features shader-authoring --locked -- shader_parse::

# Tilemap3D cells, orientations, coordinates and assets
[private, group("tilemap")]
[metadata("id=tilemap.tilemap3d", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-tilemap3d:
    cargo nextest run --no-fail-fast -p acacia-tilemap --lib --no-default-features --features render-3d --locked -- tilemap3d::

# Tilemap3D chunk collision generation.
[private, group("tilemap")]
[metadata("id=tilemap.tilemap3d-physics", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest", "packages=acacia-physics3d")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-tilemap3d-physics:
    cargo nextest run --no-fail-fast -p acacia-tilemap --lib --no-default-features --features physics-3d --locked -- tilemap3d::tests::collision::

# Tilemap3D navigation bake surfaces.
[private, group("tilemap")]
[metadata("id=tilemap.tilemap3d-navigation", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest", "packages=acacia-navigation3d")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-tilemap3d-navigation:
    cargo nextest run --no-fail-fast -p acacia-tilemap --lib --no-default-features --features navigation-3d --locked -- tilemap3d::tests::navigation::

# Tilemap3D node files hydrating their cells from the data asset
[private, group("tilemap")]
[metadata("id=tilemap.tilemap3d-node", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-tilemap3d-node:
    cargo nextest run --no-fail-fast -p acacia-tilemap --test integration --features tilemap3d,authoring --locked -- tilemap3d::

# Tilemap3D chunk colliders under rapier
[private, group("tilemap")]
[metadata("id=tilemap.tilemap3d-collision", "timeout=240", "host=dev-only-host", "resource=acacia-acceptance-bin", "kind=nextest", "needs=cargo-nextest", "packages=acacia-tilemap3d,acacia-physics3d")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-tilemap3d-collision:
    cargo nextest run --no-fail-fast -p acacia-acceptance --test integration --no-default-features --features acacia-tilemap3d,acacia-physics3d --locked -- tilemap3d_physics3d::

# Tilemap3D scripting FFI and the TileData3D codec
[private, group("tilemap")]
[metadata("id=tilemap.tilemap3d-ffi", "timeout=240", "host=per-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-tilemap3d-ffi:
    cargo nextest run --no-fail-fast -p acacia-tilemap3d-ffi --test integration --locked -- tilemap3d_ffi::
