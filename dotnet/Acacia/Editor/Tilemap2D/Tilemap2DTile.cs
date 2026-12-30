using Acacia.Editor.Tilemap;

namespace Acacia.Editor.Tilemap2D;

internal sealed record Tilemap2DTile(
    uint Id,
    string Name,
    Guid Preview,
    float[] SpriteRect,
    TilemapAutoTileRef? AutoTile = null
);
