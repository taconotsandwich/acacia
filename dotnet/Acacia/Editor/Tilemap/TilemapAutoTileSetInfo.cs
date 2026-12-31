namespace Acacia.Editor.Tilemap;

internal sealed record TilemapAutoTileSetInfo(
    int Index,
    string Name,
    string Mode,
    TilemapAutoTileTerrainInfo[] Terrains
);
