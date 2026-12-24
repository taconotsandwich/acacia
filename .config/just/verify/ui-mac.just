# authored editor UI menu shortcuts routed with Command, as the macOS menu bar routes them
[private, group("ui-mac")]
[metadata("id=ui-mac.editor-menu-bar", "timeout=1800", "host=macos-aarch64", "kind=libtest")]
ui-mac-editor-menu-bar:
    cargo test -p acacia-editor-app --no-default-features --features editor-package-acacia-editor,import-worker-fixtures --test macos_menu_bar --locked

# macOS GUI preflight
[private, group("ui-mac")]
[metadata("id=ui-mac.preflight", "timeout=2700", "host=macos-aarch64", "probe=macos-gui", "resource=ui-session", "kind=libtest")]
ui-mac-preflight:
    cargo test -p acacia-dev-probe --bin acacia-dev-probe tests::mac_ui_preflight --locked -- --ignored --exact

# macOS development bundle the native editor smoke launches
[private, group("ui-mac")]
[metadata("id=ui-mac.editor-bundle", "timeout=3600", "host=macos-aarch64", "resource=dotnet-output,acacia-import-worker-bin", "profile=full")]
ui-mac-editor-bundle: ui-mac-preflight
    just bundle build full -- --target-platform macos

# macOS native editor window automation
[private, group("ui-mac")]
[metadata("id=ui-mac.native-editor-smoke", "timeout=900", "host=macos-aarch64", "probe=macos-gui", "resource=gpu,ui-session", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
ui-mac-native-editor-smoke: ui-mac-editor-bundle
    cargo test -p acacia-dev-probe --bin acacia-dev-probe tests::mac_ui_native_editor_smoke --locked -- --ignored --exact

# macOS editor plugin, editor C# and Play on a real project in the staged bundle
[private, group("ui-mac")]
[metadata("id=ui-mac.native-plugin-editor", "timeout=1800", "host=macos-aarch64", "probe=macos-gui", "resource=gpu,ui-session", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
ui-mac-native-plugin-editor: ui-mac-editor-bundle
    cargo test -p acacia-dev-probe --bin acacia-dev-probe tests::mac_ui_native_plugin_editor --locked -- --ignored --exact
