using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tilemap3D;

internal interface ITileData3D
{
    byte[] ToBytes();
    BoundsInt CellBounds { get; }
    int UsedCellCount { get; }
    TileCell3D GetTile(Vector3Int cell);
    void SetTile(Vector3Int cell, int tileId, CellOrientation orientation);
    void BoxFill(BoundsInt area, int tileId, CellOrientation orientation);
    void GetUsedCells(List<Vector3Int> results);
    void ResizeBounds(BoundsInt bounds);
    void CompressBounds();
    bool Raycast(Vector3 origin, Vector3 direction, Vector3 cellSize, float distance, out CellHit hit);
}
