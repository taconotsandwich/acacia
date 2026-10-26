use super::*;

pub(super) fn import(
    importer: &AcaciaDataImporter,
    ctx: &ImportExecuteRequest,
) -> Result<ImportResult, AssetRegistryError> {
    if !importer.tilemap3d_enabled {
        return unsupported_typed_acaciadata(ctx, TILE_DATA_3D_TYPE_NAME, "acacia-tilemap3d");
    }
    #[cfg(feature = "acacia-tilemap3d")]
    {
        let source = fs::read_to_string(ctx.source_path())?;
        let data =
            acacia_tilemap::tilemap3d::TileData3D::from_source(&source).map_err(|error| {
                AssetRegistryError::Import(format!("{}: {error}", ctx.source_path()))
            })?;
        write_single_output(ctx, TILE_DATA_3D_TYPE_NAME, &data.to_bytes(), Vec::new())
    }
    #[cfg(not(feature = "acacia-tilemap3d"))]
    {
        unsupported_typed_acaciadata(ctx, TILE_DATA_3D_TYPE_NAME, "acacia-tilemap3d")
    }
}
