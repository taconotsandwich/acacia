using Acacia.Editor.Tilemap;

namespace Acacia.Editor.Tilemap3D;

internal sealed record Tilemap3DTile(
    uint Id,
    string Name,
    Guid Preview,
    Tilemap3DPart[] Parts,
    TilemapAutoTileRef? AutoTile = null
);
