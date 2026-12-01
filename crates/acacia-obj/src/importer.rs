use std::path::{Path, PathBuf};

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_import_core::ImporterRegistry;
use acacia_import_core::model_importer::{AtexModelImporter, ModelFormatImporter};
use acacia_model_import::{ModelImportCapabilities, TextureEncoder};

/// Importer specification for Wavefront OBJ files, injected with
/// `AtexTextureEncoder` via [`AtexModelImporter`].
#[derive(Debug, Default, Clone, Copy)]
struct ObjFormat;

impl ModelFormatImporter for ObjFormat {
    fn id(&self) -> &'static str {
        "obj"
    }

    fn algorithm_version(&self) -> &'static str {
        crate::OBJ_IMPORTER_ALGORITHM
    }

    fn package(&self) -> &'static str {
        "acacia-import-obj"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["obj"]
    }

    fn capabilities(&self) -> ModelImportCapabilities {
        crate::model_import_capabilities()
    }

    fn input_files(&self, source: &Path, asset_root: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
        crate::obj_importer::model_input_files(source, asset_root)
    }

    fn import_with_encoder(
        &self,
        ctx: &ImportExecuteRequest,
        encoder: &dyn TextureEncoder,
    ) -> Result<ImportResult, AssetRegistryError> {
        crate::ObjImporter.import_with_encoder(ctx, encoder)
    }
}

#[cfg(test)]
const fn importer() -> AtexModelImporter<ObjFormat> {
    AtexModelImporter::new(ObjFormat)
}

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_builtin(AtexModelImporter::new(ObjFormat));
}

#[cfg(test)]
#[path = "tests/importer/mod.rs"]
mod tests;
