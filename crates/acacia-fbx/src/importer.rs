use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, ImportValidateSettingsRequest, Importer, ImporterMetadata,
};
use acacia_import_core::ImporterRegistry;

/// Importer for FBX files.
///
/// Delegates to [`crate::FbxImporter`], which extracts meshes, skeletons,
/// skins, animation clips, and materials into typed import outputs. An
/// [`AtexTextureEncoder`](acacia_import_core::atex_texture_encoder::AtexTextureEncoder) is
/// injected so embedded textures are compressed through the same ATEX pipeline
/// standalone image files get, keyed to the exact import target.
#[derive(Debug, Clone, Copy)]
struct FbxImporter {
    animation_enabled: bool,
}

impl FbxImporter {
    const fn new(animation_enabled: bool) -> Self {
        Self { animation_enabled }
    }

    const fn capabilities(&self) -> acacia_model_import::ModelImportCapabilities {
        crate::model_import_capabilities(self.animation_enabled && cfg!(feature = "animation"))
    }
}

impl Default for FbxImporter {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Importer for FbxImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "fbx",
            if self.animation_enabled && cfg!(feature = "animation") {
                crate::FBX_IMPORTER_ANIMATED_ALGORITHM
            } else {
                crate::FBX_IMPORTER_STATIC_ALGORITHM
            },
            "acacia-import-fbx",
            ["fbx"],
            ImportStage::Aggregate,
        )
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let encoder =
            acacia_import_core::atex_texture_encoder::AtexTextureEncoder::from_target(ctx.target());
        crate::FbxImporter.import_with_encoder_and_animation(ctx, &encoder, self.animation_enabled)
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_model_import::model_import_settings_schema(self.capabilities())
    }

    fn validate_settings(
        &self,
        request: &ImportValidateSettingsRequest,
    ) -> Result<(), AssetRegistryError> {
        acacia_model_import::decode_model_import_settings(&request.settings, self.capabilities())?;
        Ok(())
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(crate::FbxImporter
            .analyze_with_animation(
                request,
                self.animation_enabled && cfg!(feature = "animation"),
            )?
            .with_action_variant(self.metadata().algorithm_version)?)
    }
}

pub fn register(registry: &mut impl ImporterRegistry, animation_enabled: bool) {
    registry.register_builtin(FbxImporter::new(animation_enabled));
}

#[cfg(test)]
#[path = "tests/importer/mod.rs"]
mod tests;
