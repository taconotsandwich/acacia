#![forbid(unsafe_code)]

mod image_import_settings;
mod image_importer;
mod shader_importer;

use acacia_import_core::ImporterRegistry;

pub use image_importer::{IMAGE_IMPORTER_ALGORITHM, ImageImporter, TerrainImageImporter};

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_builtin(ImageImporter::default());
    registry.register_builtin(shader_importer::ShaderImporter);
}

pub fn register_with_terrain(registry: &mut impl ImporterRegistry, terrain_importer: impl TerrainImageImporter) {
    registry.register_builtin(ImageImporter::default().with_terrain_importer(terrain_importer));
    registry.register_builtin(shader_importer::ShaderImporter);
}

#[cfg(feature = "ui")]
pub fn register_ui_authoring() {
    acacia_ui_authoring::register_ui_authoring_fragment(acacia_vfx::unstable::ui::vfx_authoring_fragment);
}

#[cfg(all(test, feature = "ui"))]
mod ui_authoring_tests {
    #[test]
    fn register_ui_authoring_exposes_vfx_view() {
        super::register_ui_authoring();
        let fragments = acacia_ui_authoring::selected_ui_authoring_fragments();
        assert!(
            fragments
                .iter()
                .any(|fragment| fragment.owner().as_str() == acacia_vfx::unstable::ui::VFX_AUTHORING_OWNER)
        );
    }
}
