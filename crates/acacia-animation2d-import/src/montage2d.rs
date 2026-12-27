//! 2D animation montages, compiled against the imported `AnimationClip2D`
//! assets their sections reference.

use std::collections::HashSet;
use std::sync::Arc;

use acacia_animation2d::montage::{Montage2DSource, encode_montage_2d};
use acacia_animation2d::tracks::decode_animation_clip_2d;
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed::write_single_output;
use acacia_import_core::typed_data::{FieldReference, TypedDataImporter};

const MONTAGE_2D_TYPE_NAME: &str = "acacia.animation2d.montage";

pub(crate) fn montage_2d() -> Arc<dyn TypedDataImporter> {
    Arc::new(Montage2DImporter)
}

struct Montage2DImporter;

impl TypedDataImporter for Montage2DImporter {
    fn type_name(&self) -> &'static str {
        MONTAGE_2D_TYPE_NAME
    }

    fn references(&self, source: AcaciaDataSource<'_>) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let montage = read_source(source)?.montage;
        let mut seen = HashSet::new();
        let mut references = Vec::new();
        for (index, section) in montage.sections.iter().enumerate() {
            let clip = section.clip;
            if seen.insert(clip) {
                references.push(FieldReference::new(
                    format!("montage.sections[{index}].clip"),
                    clip.to_string(),
                ));
            }
        }
        Ok(references)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        let descriptor = read_source(source)?.montage;
        let montage = descriptor
            .compile(|clip_id| {
                let bytes = ctx.read_asset_dependency(clip_id).ok()?;
                let clip = decode_animation_clip_2d(&bytes).ok()?;
                Some(clip.duration())
            })
            .map_err(|error| AssetRegistryError::Import(format!("{}: {error}", ctx.source_path())))?;
        let bytes = encode_montage_2d(&montage).map_err(|error| AssetRegistryError::Import(error.to_string()))?;
        let dependencies = ctx
            .asset_dependencies()
            .iter()
            .map(acacia_asset::ImportAssetDependency::asset_id)
            .collect();
        write_single_output(ctx, MONTAGE_2D_TYPE_NAME, &bytes, dependencies)
    }
}

fn read_source(source: AcaciaDataSource<'_>) -> Result<Montage2DSource, AssetRegistryError> {
    let source: Montage2DSource = source.deserialize()?;
    source
        .validate_header()
        .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
    Ok(source)
}

#[cfg(test)]
#[path = "tests/montage2d/mod.rs"]
mod tests;
