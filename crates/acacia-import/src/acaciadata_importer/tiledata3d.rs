//! `acacia.tilemap.tiledata3d` sources, which bake to the stored cell format of
//! the 3D tilemap package.

use std::sync::Arc;

#[cfg(feature = "acacia-tilemap3d")]
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};

#[cfg(feature = "acacia-tilemap3d")]
use acacia_import_core::source::AcaciaDataSource;
#[cfg(feature = "acacia-tilemap3d")]
use acacia_import_core::typed::write_single_output;
use acacia_import_core::typed_data::{TypedDataImporter, UnavailableTypedData};

pub(super) const TILE_DATA_3D_TYPE_NAME: &str = "acacia.tilemap.tiledata3d";

/// The importer of 3D tile data, when the project enables its package.
pub(super) fn tile_data_3d(enabled: bool) -> Arc<dyn TypedDataImporter> {
    #[cfg(feature = "acacia-tilemap3d")]
    if enabled {
        return Arc::new(TileData3DImporter);
    }
    #[cfg(not(feature = "acacia-tilemap3d"))]
    let _ = enabled;
    Arc::new(UnavailableTypedData {
        type_name: TILE_DATA_3D_TYPE_NAME,
        package: "acacia-tilemap3d",
    })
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
