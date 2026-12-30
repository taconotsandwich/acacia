fn main() {
    #[cfg(feature = "plugin")]
    acacia_editor_build::compile_package_editor_assets("acacia-tilemap-editor", "editor-assets");
}
