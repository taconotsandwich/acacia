# Linux KDE GUI preflight
[group("ui-linux"), group("linux")]
[metadata("id=ui-linux.preflight", "timeout=60", "host=linux-x86_64", "probe=linux-kde-gui", "resource=ui-session,acacia-cli-bin,acacia-dev-test-bin,acacia-play-child-bin", "kind=libtest")]
ui-linux-preflight:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev tests::linux_ui_preflight -- --ignored --exact

# Linux KDE viewport render readback
[group("ui-linux"), group("linux")]
[metadata("id=ui-linux.viewport-render", "timeout=240", "host=linux-x86_64", "probe=linux-kde-gui", "resource=gpu,ui-session", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("RUST_TEST_THREADS", "1")]
ui-linux-viewport-render:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-shell --test viewport_render reload_world_preserves_editor_camera -- --exact --test-threads=1

# Linux KDE viewport resize readback
[group("ui-linux"), group("linux")]
[metadata("id=ui-linux.viewport-resize", "timeout=240", "host=linux-x86_64", "probe=linux-kde-gui", "resource=gpu,ui-session", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("RUST_TEST_THREADS", "1")]
ui-linux-viewport-resize:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-shell --test viewport_render play_overlay::resize_changes_readback_dimensions -- --exact --test-threads=1
