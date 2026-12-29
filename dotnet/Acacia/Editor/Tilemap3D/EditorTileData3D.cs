using System.Numerics;
using System.Text.Json;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor.Tilemap3D;

internal sealed class EditorTileData3D : ITileData3D
{
    private static readonly JsonSerializerOptions Json = new() { PropertyNameCaseInsensitive = true };
    private string? _bytes;

    internal EditorTileData3D(byte[]? source)
    {
        _bytes = source is null ? null : Convert.ToBase64String(source);
        try
        {
            _bytes = Query<string>(new { kind = source is null ? "new" : "decode" });
        }
        catch (ArgumentException error) when (source is not null)
        {
            throw new InvalidDataException(error.Message, error);
        }
    }

    public byte[] ToBytes() => Convert.FromBase64String(_bytes!);

    public BoundsInt CellBounds
    {
        get
        {
            var bounds = Query<CodecBounds>(new { kind = "bounds" });
            return new(Vector(bounds.Position), Vector(bounds.Size));
        }
    }
    public int UsedCellCount => Query<int>(new { kind = "count" });

    public TileCell3D GetTile(Vector3Int cell) => Query<CodecCell>(new { kind = "get", cell = Array(cell) }).Value;

    public void SetTile(Vector3Int cell, int tileId, CellOrientation orientation) =>
        Mutate(
            new
            {
                kind = "set",
                cell = Array(cell),
                tile = tileId,
                orientation = orientation.Index,
            }
        );

    public void BoxFill(BoundsInt area, int tileId, CellOrientation orientation) =>
        Mutate(
            new
            {
                kind = "fill",
                position = Array(area.Position),
                size = Array(area.Size),
                tile = tileId,
                orientation = orientation.Index,
            }
        );

    public void GetUsedCells(List<Vector3Int> results)
    {
        var cells = Query<int[][]>(new { kind = "cells" });
        results.Clear();
        results.AddRange(cells.Select(Vector));
    }

    public void ResizeBounds(BoundsInt bounds) =>
        Mutate(
            new
            {
                kind = "resize",
                position = Array(bounds.Position),
                size = Array(bounds.Size),
            }
        );

    public void CompressBounds() => Mutate(new { kind = "compress" });

    public bool Raycast(Vector3 origin, Vector3 direction, Vector3 cellSize, float distance, out CellHit hit)
    {
        var result = Query<CodecHit?>(
            new
            {
                kind = "raycast",
                origin = Array(origin),
                direction = Array(direction),
                cellSize = Array(cellSize),
                distance = float.IsPositiveInfinity(distance) ? (float?)null : distance,
            }
        );
        hit = result is null
            ? default
            : new(Vector(result.Cell), Vector(result.Normal), result.Distance, result.Value.Value);
        return result is not null;
    }

    private void Mutate(object operation) => _bytes = Query<string>(operation);

    private T Query<T>(object operation) =>
        JsonSerializer.Deserialize<T>(
            EditorApi.InvokeRuntimeAdapter<string>(
                RouteIds.EDITOR_SESSION_TILE_DATA_QUERY,
                EditorApi.Arg("dimension", "3d"),
                EditorApi.Arg("request", JsonSerializer.Serialize(new { bytes = _bytes, operation }))
            ),
            Json
        )!;

    private static int[] Array(Vector3Int vector) => [vector.X, vector.Y, vector.Z];

    private static float[] Array(Vector3 vector) => [vector.X, vector.Y, vector.Z];

    private static Vector3Int Vector(int[] values) => new(values[0], values[1], values[2]);

    private sealed record CodecBounds(int[] Position, int[] Size);

    private sealed record CodecCell(int Tile, byte Orientation)
    {
        internal TileCell3D Value => new(Tile, new CellOrientation(Orientation));
    }

    private sealed record CodecHit(int[] Cell, int[] Normal, float Distance, CodecCell Value);
}
