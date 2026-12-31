using Acacia.Editor.Tilemap;

namespace Acacia.Editor.Tilemap2D;

internal sealed record Tilemap2DTileset(
    Tilemap2DTile[] Tiles,
    int[] TileSize,
    TilemapAutoTileSetInfo[]? AutoTileSets = null
);
