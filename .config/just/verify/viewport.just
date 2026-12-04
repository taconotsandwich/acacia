# UI canvas viewport pointer mapping
[private, group("viewport")]
[metadata("id=viewport.canvas-pointer-mapping", "timeout=720", "host=per-host", "kind=libtest")]
viewport-canvas-pointer-mapping:
    cargo test -p acacia-ui-mount scaled_overlay_pointer_maps_viewport_position_to_canvas_layout --locked

# editor shell viewport reload model
[private, group("viewport")]
[metadata("id=viewport.reload-model", "timeout=600", "host=dev-only-host", "kind=nextest", "needs=cargo-nextest", "packages=every")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
viewport-reload-model:
    cargo nextest run --no-fail-fast -p acacia-editor-app --test integration --no-default-features --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui reload_world_does_not_accumulate_entities --locked

# editor shell viewport command surface
[private, group("viewport")]
[metadata("id=viewport.command-surface", "timeout=1680", "host=dev-only-host", "kind=nextest", "needs=cargo-nextest", "packages=every")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
viewport-command-surface:
    cargo nextest run --no-fail-fast -p acacia-editor-app --test integration --no-default-features --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui play_overlay::execute_command_runs_builtins_on_preview_world --locked

# editor viewport render readback
[private, group("viewport")]
[metadata("id=viewport.render-readback", "timeout=2160", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
viewport-render-readback:
    cargo test -p acacia-editor-app --test integration --no-default-features --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui reload_world_preserves_editor_camera --locked -- --exact

# editor viewport resize readback
[private, group("viewport")]
[metadata("id=viewport.resize-readback", "timeout=2160", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest", "packages=every")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
viewport-resize-readback:
    cargo test -p acacia-editor-app --test integration --no-default-features --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui play_overlay::resize_changes_readback_dimensions --locked -- --exact
