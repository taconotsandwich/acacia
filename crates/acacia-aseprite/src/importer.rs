use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};

use crate::emit::emit_import;
use crate::external::{collect_external_inputs, resolve_external_tilesets};
use crate::{decode_document, AsepriteError, AsepriteImportSettings};

pub const ASEPRITE_IMPORTER_FINGERPRINT: &str = "aseprite-native";

pub struct AsepriteImporter;

impl Importer for AsepriteImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "aseprite",
            ASEPRITE_IMPORTER_FINGERPRINT,
            "acacia-import-aseprite",
            ["aseprite", "ase"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        crate::settings::aseprite_import_settings_schema()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let source = Path::new(request.source_path());
        let asset_dir = Path::new(request.asset_root());
        AsepriteImportSettings::decode(request.settings(), source).map_err(asset_error)?;
        let mut fingerprint_inputs =
            collect_external_inputs(source, asset_dir).map_err(asset_error)?;
        fingerprint_inputs.sort();
        fingerprint_inputs.dedup();
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_fingerprint_inputs(fingerprint_inputs)?)
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let source_path = PathBuf::from(ctx.source_path());
        let asset_dir = PathBuf::from(ctx.asset_root());
        let bytes = fs::read(&source_path).map_err(|source| {
            asset_error(AsepriteError::Io {
                path: source_path.clone(),
                source,
            })
        })?;
        let mut document = decode_document(&bytes).map_err(asset_error)?;
        let settings =
            AsepriteImportSettings::decode(ctx.settings(), &source_path).map_err(asset_error)?;
        resolve_external_tilesets(&mut document, &source_path, &asset_dir).map_err(asset_error)?;
        emit_import(ctx, &document, &settings).map_err(asset_error)
    }
}

fn asset_error(error: AsepriteError) -> AssetRegistryError {
    AssetRegistryError::Import(error.to_string())
}
