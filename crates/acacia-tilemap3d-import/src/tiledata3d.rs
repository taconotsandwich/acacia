//! `acacia.tilemap.tiledata3d` sources, which bake to the stored cell format of
//! the 3D tilemap package.

use std::sync::Arc;

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};

use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed::write_single_output;
use acacia_import_core::typed_data::TypedDataImporter;

pub(super) const TILE_DATA_3D_TYPE_NAME: &str = "acacia.tilemap.tiledata3d";

pub(super) fn tile_data_3d() -> Arc<dyn TypedDataImporter> {
    Arc::new(TileData3DImporter)
}

pub(super) struct TileData3DImporter;

impl TypedDataImporter for TileData3DImporter {
    fn type_name(&self) -> &'static str {
        TILE_DATA_3D_TYPE_NAME
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        let data = acacia_tilemap::tilemap3d::TileData3D::from_source(source.text())
            .map_err(|error| AssetRegistryError::Import(format!("{}: {error}", request.source_path())))?;
        let bytes = acacia_tilemap::engine::tilemap3d::tile_data_3d_to_bytes(&data)
            .map_err(|error| AssetRegistryError::Import(format!("{}: {error}", request.source_path())))?;
        write_single_output(request, TILE_DATA_3D_TYPE_NAME, &bytes, Vec::new())
    }
}
