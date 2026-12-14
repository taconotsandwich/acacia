# World View cross-package GPU integration tests
[private, group("gpu")]
[metadata("id=gpu.world-view", "timeout=1200", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
gpu-world-view:
    cargo test --locked -p acacia-world-view-integration --test integration --all-features -- world_view_rendering2d_environment3d::scene_sky:: world_view_rendering2d_post::scene_view_2d:: world_view_rendering2d_ui::import_catalog:: world_view_rendering2d_ui::scene_view_2d:: world_view_rendering_dimensions::capture:: world_view_rendering_dimensions::scene_view_2d:: world_view_rendering_navigation3d::navigation_overlay_tests:: world_view_rendering_rendering2d::capture:: world_view_rendering_rendering2d::first_frame:: world_view_rendering_rendering2d::scene_view_2d:: world_view_rendering_terrain2d::terrain2d:: world_view_rendering_tilemap3d::tilemap3d:: world_view_rendering_ui::first_frame:: world_view_rendering_ui::import_catalog:: world_view_tilemap_rendering3d::capture::
