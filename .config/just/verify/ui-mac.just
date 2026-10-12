# macOS GUI preflight
[group("ui-mac"), group("mac")]
[metadata("id=ui-mac.preflight", "timeout=300", "host=macos-aarch64", "probe=macos-gui", "resource=ui-session,acacia-cli-bin,acacia-dev-test-bin,acacia-play-child-bin", "kind=libtest")]
ui-mac-preflight:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev tests::mac_ui_preflight -- --ignored --exact

# macOS native editor window automation
[group("ui-mac"), group("mac")]
[metadata("id=ui-mac.native-editor-smoke", "timeout=900", "host=macos-aarch64", "probe=macos-gui", "resource=gpu,ui-session,acacia-cli-bin,acacia-dev-test-bin,acacia-play-child-bin", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("RUST_TEST_THREADS", "1")]
ui-mac-native-editor-smoke:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev tests::mac_ui_native_editor_smoke -- --ignored --exact --test-threads=1

# macOS viewport render readback
[group("ui-mac"), group("mac")]
[metadata("id=ui-mac.viewport-render", "timeout=240", "host=macos-aarch64", "probe=macos-gui", "resource=gpu,ui-session", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("RUST_TEST_THREADS", "1")]
ui-mac-viewport-render:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-shell --test viewport_render reload_world_preserves_editor_camera -- --exact --test-threads=1

# macOS viewport resize readback
[group("ui-mac"), group("mac")]
[metadata("id=ui-mac.viewport-resize", "timeout=240", "host=macos-aarch64", "probe=macos-gui", "resource=gpu,ui-session", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("RUST_TEST_THREADS", "1")]
ui-mac-viewport-resize:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-shell --test viewport_render play_overlay::resize_changes_readback_dimensions -- --exact --test-threads=1
