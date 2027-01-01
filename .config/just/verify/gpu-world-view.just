# World View UI cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-rendering-ui", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-editor")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-rendering-ui:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-rendering,acacia-ui --test integration -- world_view_rendering_ui::first_frame:: world_view_rendering_ui::import_catalog::

# World View Rendering2D cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-rendering2d", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-editor,acacia-rendering2d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-rendering2d:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-rendering2d --test integration -- world_view_rendering_rendering2d::capture:: world_view_rendering_rendering2d::first_frame:: world_view_rendering_rendering2d::scene_view2d::

# World View Rendering2D and UI cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-rendering2d-ui", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-editor,acacia-rendering2d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-rendering2d-ui:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-rendering2d,acacia-ui --test integration -- world_view_rendering2d_ui::import_catalog:: world_view_rendering2d_ui::scene_view2d::

# World View Rendering2D and Post cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-rendering2d-post", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-rendering2d-post:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-rendering2d,acacia-post --test integration -- world_view_rendering2d_post::scene_view2d::

# World View Rendering2D and Environment3D cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-rendering2d-environment3d", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-rendering2d-environment3d:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-rendering2d,acacia-environment3d --test integration -- world_view_rendering2d_environment3d::scene_sky::

# World View 2D/3D cross-dimension GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-rendering-dimensions", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-rendering-dimensions:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-rendering2d,acacia-rendering3d --test integration -- world_view_rendering_dimensions::capture:: world_view_rendering_dimensions::scene_view2d::

# World View Terrain2D cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-rendering-terrain2d", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-editor,acacia-terrain2d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-rendering-terrain2d:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-terrain2d --test integration -- world_view_rendering_terrain2d::terrain2d::

# World View Terrain3D cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-rendering-terrain3d", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-editor,acacia-terrain3d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-rendering-terrain3d:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-rendering,acacia-terrain3d --test integration -- world_view_rendering_terrain3d::terrain3d::

# World View Navigation3D cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-rendering-navigation3d", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-rendering-navigation3d:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-navigation3d,acacia-rendering3d --test integration -- world_view_rendering_navigation3d::navigation_overlay_tests::

# World View Tilemap cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-rendering-tilemap", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-editor,acacia-tilemap")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-rendering-tilemap:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-tilemap --test integration -- world_view_rendering_tilemap::tile_picking::

# World View Tilemap3D cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-rendering-tilemap3d", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=acacia-editor,acacia-tilemap3d")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-rendering-tilemap3d:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-rendering,acacia-tilemap3d --test integration -- world_view_rendering_tilemap3d::tilemap3d::

# World View Tilemap and Rendering3D cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view-tilemap-rendering3d", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view-tilemap-rendering3d:
    cargo test --locked -p acacia-world-view-integration --no-default-features --features acacia-tilemap,acacia-rendering3d --test integration -- world_view_tilemap_rendering3d::capture::
