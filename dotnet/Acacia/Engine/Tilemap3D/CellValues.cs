using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tilemap3D;

/// <summary>The checks and conversions <see cref="Tilemap3D"/> and
/// <see cref="TileData3D"/> share at the native boundary, where cells cross
/// as three <c>int</c>s and bounds as six.</summary>
internal static class CellValues
{
    internal static void RequireTileId(int tileId)
    {
        if (tileId < -1)
            throw new ArgumentOutOfRangeException(
                nameof(tileId),
                tileId,
                "Tile id must be -1 (empty) or a tileset index."
            );
    }

    internal static void RequireRay(Vector3 origin, Vector3 direction, float maxDistance)
    {
        RuntimeReferenceGuards.RequireFinite(origin, nameof(origin));
        RuntimeReferenceGuards.RequireFinite(direction, nameof(direction));
        // Infinity reaches every cell; NaN and negative reach none.
        if (float.IsNaN(maxDistance) || maxDistance < 0f)
            throw new ArgumentOutOfRangeException(
                nameof(maxDistance),
                maxDistance,
                "Max distance must be zero or more."
            );
    }

    internal static Vec3 Ffi(Vector3 v) =>
        new()
        {
            X = v.X,
            Y = v.Y,
            Z = v.Z,
        };

    internal static unsafe BoundsInt Bounds(int* bounds) =>
        new(new Vector3Int(bounds[0], bounds[1], bounds[2]), new Vector3Int(bounds[3], bounds[4], bounds[5]));

    internal static TileCell3D Cell(int tileId, byte orientation) =>
        tileId < 0 ? TileCell3D.Empty : new TileCell3D(tileId, new CellOrientation(orientation));

    internal static unsafe CellHit Hit(int* cell, int* normal, float distance, int tileId, byte orientation) =>
        new(
            new Vector3Int(cell[0], cell[1], cell[2]),
            new Vector3Int(normal[0], normal[1], normal[2]),
            distance,
            Cell(tileId, orientation)
        );

    /// <summary>Replace <paramref name="results"/> with the first
    /// <paramref name="count"/> x, y, z triples of <paramref name="cells"/>, and
    /// return that count.</summary>
    internal static int Fill(List<Vector3Int> results, ReadOnlySpan<int> cells, int count)
    {
        results.Clear();
        results.EnsureCapacity(count);
        for (int i = 0; i < count; i++)
            results.Add(new Vector3Int(cells[i * 3], cells[i * 3 + 1], cells[i * 3 + 2]));
        return count;
    }
}
