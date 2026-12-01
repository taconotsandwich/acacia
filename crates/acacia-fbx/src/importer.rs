use std::path::{Path, PathBuf};

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_import_core::ImporterRegistry;
use acacia_import_core::model_importer::{AtexModelImporter, ModelFormatImporter};
use acacia_model_import::{ModelImportCapabilities, TextureEncoder};

/// Importer specification for FBX files, injected with `AtexTextureEncoder` via
/// [`AtexModelImporter`].
#[derive(Debug, Clone, Copy)]
struct FbxFormat {
    animation_enabled: bool,
}

impl Default for FbxFormat {
    fn default() -> Self {
        Self {
            animation_enabled: true,
        }
    }
}

impl ModelFormatImporter for FbxFormat {
    fn id(&self) -> &'static str {
        "fbx"
    }

    fn algorithm_version(&self) -> &'static str {
        if self.animation_enabled && cfg!(feature = "animation") {
            crate::FBX_IMPORTER_ANIMATED_ALGORITHM
        } else {
            crate::FBX_IMPORTER_STATIC_ALGORITHM
        }
    }

    fn package(&self) -> &'static str {
        "acacia-import-fbx"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["fbx"]
    }

    fn capabilities(&self) -> ModelImportCapabilities {
        crate::model_import_capabilities(self.animation_enabled && cfg!(feature = "animation"))
    }

    fn input_files(&self, source: &Path, asset_root: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
        crate::fbx_importer::model_input_files(source, asset_root)
    }

    fn import_with_encoder(
        &self,
        ctx: &ImportExecuteRequest,
        encoder: &dyn TextureEncoder,
    ) -> Result<ImportResult, AssetRegistryError> {
        crate::FbxImporter.import_with_encoder_and_animation(ctx, encoder, self.animation_enabled)
    }

    fn with_action_variant(&self) -> bool {
        true
    }
}

#[cfg(test)]
fn importer(animation_enabled: bool) -> AtexModelImporter<FbxFormat> {
    AtexModelImporter::new(FbxFormat { animation_enabled })
}

pub fn register(registry: &mut impl ImporterRegistry, animation_enabled: bool) {
    registry.register_builtin(AtexModelImporter::new(FbxFormat { animation_enabled }));
}

#[cfg(test)]
#[path = "tests/importer/mod.rs"]
mod tests;
