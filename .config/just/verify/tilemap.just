# tilemap visible range tests
[group("tilemap"), group("mac"), group("linux"), group("all")]
[metadata("id=tilemap.visible-range", "timeout=180", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-visible-range:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --lib visible_range

# tilemap frame prep tests
[group("tilemap"), group("mac"), group("linux"), group("all")]
[metadata("id=tilemap.frame-prep", "timeout=180", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-frame-prep:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --lib frame_prep

# tilemap isometric picking tests
[group("tilemap"), group("mac"), group("linux"), group("all")]
[metadata("id=tilemap.isometric-picking", "timeout=180", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-isometric-picking:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --lib isometric_cell_from_local_picks_the_containing_diamond

# tilemap end-to-end viewport tests
[group("tilemap"), group("mac"), group("linux"), group("all")]
[metadata("id=tilemap.viewport-end-to-end", "timeout=240", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-viewport-end-to-end:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --test end_to_end --features render

# tilemap collision integration tests
[group("tilemap"), group("mac"), group("linux"), group("all")]
[metadata("id=tilemap.collision-integration", "timeout=240", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-collision-integration:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --test collision_integration --features physics-2d

# tilemap collision invalidation tests
[group("tilemap"), group("mac"), group("linux"), group("all")]
[metadata("id=tilemap.collision-invalidation", "timeout=240", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-collision-invalidation:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --test collision_invalidation --features physics-2d

# tilemap shader parse tests
[group("tilemap"), group("mac"), group("linux"), group("all")]
[metadata("id=tilemap.shader-parse", "timeout=180", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
tilemap-shader-parse:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-tilemap --test shader_parse --features shader-authoring
