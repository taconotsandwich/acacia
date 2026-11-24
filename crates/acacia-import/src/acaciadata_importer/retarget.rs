//! Animation retarget maps, compiled against the imported skeletons they map
//! between.

use std::sync::Arc;

#[cfg(feature = "acacia-animation3d")]
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};

#[cfg(feature = "acacia-animation3d")]
use acacia_import_core::source::AcaciaDataSource;
#[cfg(feature = "acacia-animation3d")]
use acacia_import_core::typed::write_single_output;
#[cfg(feature = "acacia-animation3d")]
use acacia_import_core::typed_data::FieldReference;
use acacia_import_core::typed_data::{TypedDataImporter, UnavailableTypedData};

pub(super) const RETARGET_MAP_TYPE_NAME: &str = "acacia.animation3d.retargetmap";
#[cfg(feature = "acacia-animation3d")]
pub(super) const RETARGET_MAP_ACTION: &str = "compiled-hierarchy-rest-corrections";

/// The importer of retarget maps, when the project enables 3D animation.
pub(super) fn retarget_map(enabled: bool) -> Arc<dyn TypedDataImporter> {
    #[cfg(feature = "acacia-animation3d")]
    if enabled {
        return Arc::new(RetargetMapImporter);
    }
    #[cfg(not(feature = "acacia-animation3d"))]
    let _ = enabled;
    Arc::new(UnavailableTypedData {
        type_name: RETARGET_MAP_TYPE_NAME,
        package: "acacia-animation3d",
    })
}

#[cfg(feature = "acacia-animation3d")]
struct RetargetMapImporter;

#[cfg(feature = "acacia-animation3d")]
impl TypedDataImporter for RetargetMapImporter {
    fn type_name(&self) -> &'static str {
        RETARGET_MAP_TYPE_NAME
    }

    fn action(&self) -> String {
        format!("type:{RETARGET_MAP_TYPE_NAME}:{RETARGET_MAP_ACTION}")
    }

    fn references(
        &self,
        source: AcaciaDataSource<'_>,
    ) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let map = read_source(source)?.map;
        let mut references = vec![FieldReference::new(
            "map.source_skeleton",
            map.source_skeleton.to_string(),
        )];
        if map.target_skeleton != map.source_skeleton {
            references.push(FieldReference::new(
                "map.target_skeleton",
                map.target_skeleton.to_string(),
            ));
        }
        Ok(references)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        let descriptor = read_source(source)?.map;
        let read_skeleton = |asset| -> Result<acacia_animation3d::Skeleton, AssetRegistryError> {
            let bytes = ctx.read_asset_dependency(asset)?;
            acacia_animation3d::asset_codec::decode(&bytes).map_err(|error| {
                AssetRegistryError::Import(format!(
                    "{} skeleton {asset}: {error}",
                    ctx.source_path()
                ))
            })
        };
        let map = descriptor
            .compile(
                &read_skeleton(descriptor.source_skeleton)?,
                &read_skeleton(descriptor.target_skeleton)?,
            )
            .map_err(|error| {
                AssetRegistryError::Import(format!("{}: {error}", ctx.source_path()))
            })?;
        let bytes = acacia_animation3d::asset_codec::encode(&map)
            .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
        let dependencies = ctx
            .asset_dependencies()
            .iter()
            .map(acacia_asset::ImportAssetDependency::asset_id)
            .collect();
        write_single_output(ctx, RETARGET_MAP_TYPE_NAME, &bytes, dependencies)
    }
}

#[cfg(feature = "acacia-animation3d")]
fn read_source(
    source: AcaciaDataSource<'_>,
) -> Result<acacia_animation3d::retarget::RetargetMapSource, AssetRegistryError> {
    let source: acacia_animation3d::retarget::RetargetMapSource = source.deserialize()?;
    source
        .validate_header()
        .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
    Ok(source)
}
