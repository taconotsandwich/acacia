#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

mod bmfont;
mod bmfont_importer;
mod image_import_settings;
mod image_importer;
mod shader_importer;

use acacia_asset::AssetRegistryError;
use acacia_core::Asset;
use acacia_import_core::ImporterRegistry;
use acacia_import_core::copy_importer::{CopyImporterExtension, CopyImporterExtensions};

pub use bmfont_importer::{BMFONT_IMPORTER_ALGORITHM, BmfontImporter};
pub use image_importer::{IMAGE_IMPORTER_ALGORITHM, ImageImporter, TerrainImageImporter};

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_builtin(ImageImporter::default());
    registry.register_builtin(shader_importer::ShaderImporter);
    registry.register_builtin(BmfontImporter);
}

pub fn register_with_terrain(registry: &mut impl ImporterRegistry, terrain_importer: impl TerrainImageImporter) {
    registry.register_builtin(ImageImporter::default().with_terrain_importer(terrain_importer));
    registry.register_builtin(shader_importer::ShaderImporter);
    registry.register_builtin(BmfontImporter);
}

pub fn register_copy_importer_extensions(extensions: &mut CopyImporterExtensions) {
    extensions.register(CopyImporterExtension::new(
        "ttf",
        acacia_text::Font::TYPE_NAME,
        validate_font,
    ));
    extensions.register(CopyImporterExtension::new(
        "otf",
        acacia_text::Font::TYPE_NAME,
        validate_font,
    ));
}

fn validate_font(source: &Path) -> Result<(), AssetRegistryError> {
    acacia_text::engine::font_from_bytes(&fs::read(source)?)
        .map(|_| ())
        .map_err(|error| AssetRegistryError::Import(error.to_string()))
}

#[cfg(feature = "ui")]
pub fn register_ui_authoring() {
    acacia_ui_authoring::register_ui_authoring_fragment(acacia_vfx::engine::ui::vfx_authoring_fragment);
}

#[cfg(test)]
#[path = "tests/copy_importer.rs"]
mod copy_importer_tests;

#[cfg(all(test, feature = "ui"))]
#[path = "tests/ui_authoring.rs"]
mod ui_authoring_tests;
