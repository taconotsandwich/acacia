//! Animation montages, compiled against the imported clips their sections cut.

use std::sync::Arc;

#[cfg(feature = "acacia-animation3d")]
use std::collections::HashSet;

#[cfg(feature = "acacia-animation3d")]
use acacia_animation3d::montage::MontageSource;
#[cfg(feature = "acacia-animation3d")]
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};

#[cfg(feature = "acacia-animation3d")]
use acacia_import_core::source::AcaciaDataSource;
#[cfg(feature = "acacia-animation3d")]
use acacia_import_core::typed::write_single_output;
#[cfg(feature = "acacia-animation3d")]
use acacia_import_core::typed_data::FieldReference;
use acacia_import_core::typed_data::{TypedDataImporter, UnavailableTypedData};

pub(super) const MONTAGE_TYPE_NAME: &str = "acacia.animation3d.montage";

/// The importer of montages, when the project enables 3D animation.
pub(super) fn montage(enabled: bool) -> Arc<dyn TypedDataImporter> {
    #[cfg(feature = "acacia-animation3d")]
    if enabled {
        return Arc::new(MontageImporter);
    }
    #[cfg(not(feature = "acacia-animation3d"))]
    let _ = enabled;
    Arc::new(UnavailableTypedData {
        type_name: MONTAGE_TYPE_NAME,
        package: "acacia-animation3d",
    })
}

#[cfg(feature = "acacia-animation3d")]
struct MontageImporter;

#[cfg(feature = "acacia-animation3d")]
impl TypedDataImporter for MontageImporter {
    fn type_name(&self) -> &'static str {
        MONTAGE_TYPE_NAME
    }

    fn references(
        &self,
        source: AcaciaDataSource<'_>,
    ) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let montage = read_source(source)?.montage;
        let mut seen = HashSet::new();
        let mut references = Vec::new();
        for (index, section) in montage.sections.iter().enumerate() {
            let clip = section.clip.clip_id;
            if seen.insert(clip) {
                references.push(FieldReference::new(
                    format!("montage.sections[{index}].clip.clip_id"),
                    clip.to_string(),
                ));
            }
            if let Some(map) = section.clip.retarget_map.filter(|map| seen.insert(*map)) {
                references.push(FieldReference::new(
                    format!("montage.sections[{index}].clip.retarget_map"),
                    map.to_string(),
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
            .compile(|clip| {
                let bytes = ctx.read_asset_dependency(clip.clip_id).ok()?;
                let clip: acacia_animation3d::clip::AnimationClip3D =
                    acacia_animation3d::asset_codec::decode(&bytes).ok()?;
                Some(clip.duration)
            })
            .map_err(|error| {
                AssetRegistryError::Import(format!("{}: {error}", ctx.source_path()))
            })?;
        let bytes = acacia_animation3d::asset_codec::encode(&montage)
            .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
        let dependencies = ctx
            .asset_dependencies()
            .iter()
            .map(acacia_asset::ImportAssetDependency::asset_id)
            .collect();
        write_single_output(ctx, MONTAGE_TYPE_NAME, &bytes, dependencies)
    }
}

#[cfg(feature = "acacia-animation3d")]
fn read_source(source: AcaciaDataSource<'_>) -> Result<MontageSource, AssetRegistryError> {
    let source: MontageSource = source.deserialize()?;
    source
        .validate_header()
        .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
    Ok(source)
}
