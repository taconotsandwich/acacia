//! `acacia.tilemap.tiledata3d` sources, which bake to the stored cell format of
//! the 3D tilemap package.

#[cfg(feature = "acacia-tilemap3d")]
use std::sync::Arc;

#[cfg(feature = "acacia-tilemap3d")]
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};

#[cfg(feature = "acacia-tilemap3d")]
use acacia_import_core::source::AcaciaDataSource;
#[cfg(feature = "acacia-tilemap3d")]
use acacia_import_core::typed::write_single_output;
#[cfg(feature = "acacia-tilemap3d")]
use acacia_import_core::typed_data::TypedDataImporter;

#[cfg(feature = "acacia-tilemap3d")]
pub(super) const TILE_DATA_3D_TYPE_NAME: &str = "acacia.tilemap.tiledata3d";

#[cfg(feature = "acacia-tilemap3d")]
pub(super) fn tile_data_3d() -> Arc<dyn TypedDataImporter> {
    Arc::new(TileData3DImporter)
}

#[cfg(feature = "acacia-tilemap3d")]
struct TileData3DImporter;

#[cfg(feature = "acacia-tilemap3d")]
impl TypedDataImporter for TileData3DImporter {
    fn type_name(&self) -> &'static str {
        TILE_DATA_3D_TYPE_NAME
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        let data =
            acacia_tilemap::tilemap3d::TileData3D::from_source(source.text()).map_err(|error| {
                AssetRegistryError::Import(format!("{}: {error}", request.source_path()))
            })?;
        let bytes = data.to_bytes().map_err(|error| {
            AssetRegistryError::Import(format!("{}: {error}", request.source_path()))
        })?;
        write_single_output(request, TILE_DATA_3D_TYPE_NAME, &bytes, Vec::new())
    }
}
