use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportContext, ImportResult, ImportStage, Importer,
    ImporterMetadata,
};

use crate::emit::emit_import;
use crate::external::{collect_external_inputs, resolve_external_tilesets};
use crate::{aseprite_sidecar_path, decode_document, AsepriteError, AsepriteImportSettings};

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
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        source: &Path,
        asset_dir: &Path,
        _settings: &acacia_asset::ImporterSettings,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let sidecar = aseprite_sidecar_path(source).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "Aseprite source '{}' has no file name",
                source.display()
            ))
        })?;
        let mut fingerprint_inputs = vec![sidecar.clone()];
        fingerprint_inputs.extend(collect_external_inputs(source, asset_dir).map_err(asset_error)?);
        fingerprint_inputs.sort();
        fingerprint_inputs.dedup();
        Ok(ImportAnalysis {
            fingerprint_inputs,
            claimed_sources: vec![sidecar],
        })
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source_path = PathBuf::from(&ctx.source_path);
        let asset_dir = ctx.asset_dir.as_deref().map(PathBuf::from).ok_or_else(|| {
            AssetRegistryError::Import(
                "Aseprite import requires ImportContext.asset_dir".to_string(),
            )
        })?;
        let bytes = fs::read(&source_path).map_err(|source| {
            asset_error(AsepriteError::Io {
                path: source_path.clone(),
                source,
            })
        })?;
        let mut document = decode_document(&bytes).map_err(asset_error)?;
        let settings = AsepriteImportSettings::load(&source_path).map_err(asset_error)?;
        let sidecar = aseprite_sidecar_path(&source_path).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "Aseprite source '{}' has no file name",
                source_path.display()
            ))
        })?;
        ctx.add_fingerprint_input(sidecar);
        for input in collect_external_inputs(&source_path, &asset_dir).map_err(asset_error)? {
            ctx.add_fingerprint_input(input);
        }
        resolve_external_tilesets(&mut document, &source_path, &asset_dir).map_err(asset_error)?;
        emit_import(ctx, &document, &settings).map_err(asset_error)
    }
}

fn asset_error(error: AsepriteError) -> AssetRegistryError {
    AssetRegistryError::Import(error.to_string())
}
