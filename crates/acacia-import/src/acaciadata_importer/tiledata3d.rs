use super::*;

pub(super) fn import(
    importer: &AcaciaDataImporter,
    ctx: &ImportExecuteRequest,
    text: &str,
) -> Result<ImportResult, AssetRegistryError> {
    if !importer.tilemap3d_enabled {
        return unsupported_typed_acaciadata(ctx, TILE_DATA_3D_TYPE_NAME, "acacia-tilemap3d");
    }
    #[cfg(feature = "acacia-tilemap3d")]
    {
        let data = acacia_tilemap::tilemap3d::TileData3D::from_source(text).map_err(|error| {
            AssetRegistryError::Import(format!("{}: {error}", ctx.source_path()))
        })?;
        let bytes = data.to_bytes().map_err(|error| {
            AssetRegistryError::Import(format!("{}: {error}", ctx.source_path()))
        })?;
        write_single_output(ctx, TILE_DATA_3D_TYPE_NAME, &bytes, Vec::new())
    }
    #[cfg(not(feature = "acacia-tilemap3d"))]
    {
        let _ = text;
        unsupported_typed_acaciadata(ctx, TILE_DATA_3D_TYPE_NAME, "acacia-tilemap3d")
    }
}
