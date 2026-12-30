namespace Acacia.Engine.Tilemap;

/// <summary>
/// Typed error codes written to <c>out_error</c> by 2D and 3D auto-tile C ABI
/// exports. Must match <c>acacia_tilemap_core::engine::AutoTileFfiError</c>.
/// </summary>
internal enum AutoTileFfiError : byte
{
    None = 0,
    SetOutOfRange = 1,
    TerrainOutOfRange = 2,
    NoTile = 3,
    BoundsOverflow = 4,
    BoundsAllocation = 5,
    TilesetNotLoaded = 6,
}
