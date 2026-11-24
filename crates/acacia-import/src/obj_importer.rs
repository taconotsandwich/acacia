use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, ImportValidateSettingsRequest, Importer, ImporterMetadata,
};

/// Importer for Wavefront OBJ files.
///
/// Delegates to [`acacia_obj::ObjImporter`], which parses `.obj` geometry with
/// ufbx, resolves the companion `.mtl` and its texture maps, and emits assets
/// through the shared model-import pipeline. An
/// [`AtexTextureEncoder`](acacia_import_core::atex_texture_encoder::AtexTextureEncoder) is
/// injected so a model's textures are compressed through the same ATEX pipeline
/// standalone image files get, keyed to the exact import target.
pub struct ObjImporter;

impl Importer for ObjImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "obj",
            acacia_obj::OBJ_IMPORTER_ALGORITHM,
            "acacia-import-obj",
            ["obj"],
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
        acacia_obj::ObjImporter.import_with_encoder(ctx, &encoder)
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_model_import::model_import_settings_schema(acacia_obj::model_import_capabilities())
    }

    fn validate_settings(
        &self,
        request: &ImportValidateSettingsRequest,
    ) -> Result<(), AssetRegistryError> {
        acacia_model_import::decode_model_import_settings(
            &request.settings,
            acacia_obj::model_import_capabilities(),
        )?;
        Ok(())
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        acacia_obj::ObjImporter.analyze(request)
    }
}

#[cfg(test)]
#[path = "tests/obj_importer/mod.rs"]
mod tests;
