fn main() {
    #[cfg(feature = "graph")]
    acacia_editor_build::compile_package_editor_assets("acacia-behavior", "editor-assets");
}
