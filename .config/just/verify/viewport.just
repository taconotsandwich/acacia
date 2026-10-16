# UI canvas viewport pointer mapping
[group("viewport"), group("general")]
[metadata("id=viewport.canvas-pointer-mapping", "timeout=720", "kind=libtest")]
viewport-canvas-pointer-mapping:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-ui scaled_overlay_pointer_maps_viewport_position_to_canvas_layout

# editor shell viewport reload model
[group("viewport"), group("unix-desktop")]
[metadata("id=viewport.reload-model", "timeout=600", "host=unix-desktop", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
viewport-reload-model:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-editor-shell --test integration --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui reload_world_does_not_accumulate_entities

# editor shell viewport command surface
[group("viewport"), group("unix-desktop")]
[metadata("id=viewport.command-surface", "timeout=1680", "host=unix-desktop", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
viewport-command-surface:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-editor-shell --test integration --features editor-package-acacia-editor,editor-package-acacia-rendering2d,editor-package-acacia-rendering3d,editor-package-acacia-ui play_overlay::execute_command_runs_builtins_on_preview_world
