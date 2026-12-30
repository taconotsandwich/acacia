using Acacia.Editor.Tilemap;

namespace Acacia.Editor.Tilemap3D;

internal sealed record Tilemap3DTileset(Tilemap3DTile[] Tiles, TilemapAutoTileSetInfo[]? AutoTileSets = null);
