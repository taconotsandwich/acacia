# macOS GUI preflight
[private]
[group("ui-mac"), group("macos")]
[metadata("id=ui-mac.preflight", "timeout=2700", "host=macos-aarch64", "probe=macos-gui", "resource=ui-session", "kind=libtest")]
ui-mac-preflight:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-probe --bin acacia-dev-probe tests::mac_ui_preflight --locked -- --ignored --exact

# macOS development bundle the native editor smoke launches
[private]
[group("ui-mac"), group("macos")]
[metadata("id=ui-mac.editor-bundle", "timeout=3600", "host=macos-aarch64", "resource=dotnet-output,acacia-play-child-bin")]
ui-mac-editor-bundle: ui-mac-preflight
    env -u CARGO_BUILD_TARGET just bundle build full -- --target-platform macos

# macOS native editor window automation
[private]
[group("ui-mac"), group("macos")]
[metadata("id=ui-mac.native-editor-smoke", "timeout=900", "host=macos-aarch64", "probe=macos-gui", "resource=gpu,ui-session", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
ui-mac-native-editor-smoke: ui-mac-editor-bundle
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-probe --bin acacia-dev-probe tests::mac_ui_native_editor_smoke --locked -- --ignored --exact

# macOS editor plugin, editor C# and Play on a real project in the staged bundle
[private]
[group("ui-mac"), group("macos")]
[metadata("id=ui-mac.native-plugin-editor", "timeout=1800", "host=macos-aarch64", "probe=macos-gui", "resource=gpu,ui-session", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
ui-mac-native-plugin-editor: ui-mac-editor-bundle
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-probe --bin acacia-dev-probe tests::mac_ui_native_plugin_editor --locked -- --ignored --exact
