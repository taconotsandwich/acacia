#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use acacia_asset::AssetRegistryError;
use acacia_core::Asset;
use acacia_import_core::ImporterRegistry;
use acacia_import_core::copy_importer::{CopyImporterExtension, CopyImporterExtensions};

mod ui_document_importer;
mod vector_image_importer;

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_builtin(ui_document_importer::UiDocumentImporter);
    registry.register_builtin(vector_image_importer::VectorImageImporter);
}

pub fn register_copy_importer_extensions(extensions: &mut CopyImporterExtensions) {
    extensions.exclude_builtin("svg");
    extensions.register(CopyImporterExtension::new(
        "ttf",
        acacia_ui_text::Font::TYPE_NAME,
        validate_font,
    ));
    extensions.register(CopyImporterExtension::new(
        "otf",
        acacia_ui_text::Font::TYPE_NAME,
        validate_font,
    ));
    extensions.register(CopyImporterExtension::new(
        "css",
        acacia_ui_core::CascadingStyleSheets::TYPE_NAME,
        validate_stylesheet,
    ));
}

fn validate_font(source: &Path) -> Result<(), AssetRegistryError> {
    acacia_ui_text::Font::from_bytes(&fs::read(source)?)
        .map(|_| ())
        .map_err(|error| AssetRegistryError::Import(error.to_string()))
}

fn validate_stylesheet(source: &Path) -> Result<(), AssetRegistryError> {
    fs::read_to_string(source)?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/copy_importer/mod.rs"]
mod copy_importer_tests;
