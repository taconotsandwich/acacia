using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tilemap2D;

internal interface ITileData2D
{
    byte[] ToBytes();
    RectInt CellBounds { get; }
    TileCell2D GetTile(Vector2Int cell);
    void SetTile(Vector2Int cell, TileCell2D tile);
    void ResizeBounds(RectInt bounds);
    void CompressBounds();
}
