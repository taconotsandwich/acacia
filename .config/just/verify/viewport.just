# UI canvas viewport pointer mapping
[private]
[group("viewport"), group("host")]
[metadata("id=viewport.canvas-pointer-mapping", "timeout=720", "host=per-host", "kind=libtest")]
viewport-canvas-pointer-mapping:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-ui scaled_overlay_pointer_maps_viewport_position_to_canvas_layout --locked

# editor shell viewport reload model
[private]
[group("viewport"), group("dev-only-host")]
[metadata("id=viewport.reload-model", "timeout=600", "host=dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
viewport-reload-model:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-editor-app --test integration --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui reload_world_does_not_accumulate_entities --locked

# editor shell viewport command surface
[private]
[group("viewport"), group("dev-only-host")]
[metadata("id=viewport.command-surface", "timeout=1680", "host=dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
viewport-command-surface:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-editor-app --test integration --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui play_overlay::execute_command_runs_builtins_on_preview_world --locked

# editor viewport render readback
[private]
[group("viewport"), group("dev-only-host")]
[metadata("id=viewport.render-readback", "timeout=2160", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
viewport-render-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-app --test integration reload_world_preserves_editor_camera --locked -- --exact

# editor viewport resize readback
[private]
[group("viewport"), group("dev-only-host")]
[metadata("id=viewport.resize-readback", "timeout=2160", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
viewport-resize-readback:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-app --test integration play_overlay::resize_changes_readback_dimensions --locked -- --exact
