using System.Buffers;
using System.Numerics;
using System.Text;
using System.Text.Json;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor.Tilemap3D;

internal sealed class EditorTileData3D : ITileData3D
{
    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
    };
    private readonly List<PendingEdit> _pending = [];
    private string? _bytes;

    internal EditorTileData3D(byte[]? source)
    {
        _bytes = source is null ? null : Convert.ToBase64String(source);
        try
        {
            _bytes = Query<string>(new KindOperation(source is null ? "new" : "decode"));
        }
        catch (ArgumentException error) when (source is not null)
        {
            throw new InvalidDataException(error.Message, error);
        }
    }

    public byte[] ToBytes()
    {
        Flush();
        return Convert.FromBase64String(_bytes!);
    }

    public BoundsInt CellBounds
    {
        get
        {
            Flush();
            var bounds = Query<CodecBounds>(new KindOperation("bounds"));
            return new(Vector(bounds.Position), Vector(bounds.Size));
        }
    }

    public int UsedCellCount
    {
        get
        {
            Flush();
            return Query<int>(new KindOperation("count"));
        }
    }

    public TileCell3D GetTile(Vector3Int cell)
    {
        Flush();
        return Query<CodecCell>(new CellOperation("get", Array(cell))).Value;
    }

    public void SetTile(Vector3Int cell, int tileId, CellOrientation orientation) =>
        _pending.Add(new(cell.X, cell.Y, cell.Z, tileId, orientation.Index));

    public void BoxFill(BoundsInt area, int tileId, CellOrientation orientation)
    {
        Flush();
        Mutate(new FillOperation("fill", Array(area.Position), Array(area.Size), tileId, orientation.Index));
    }

    public void GetUsedCells(List<Vector3Int> results)
    {
        Flush();
        var cells = Query<int[][]>(new KindOperation("cells"));
        results.Clear();
        results.AddRange(cells.Select(Vector));
    }

    public void ResizeBounds(BoundsInt bounds)
    {
        Flush();
        Mutate(new ResizeOperation("resize", Array(bounds.Position), Array(bounds.Size)));
    }

    public void CompressBounds()
    {
        Flush();
        Mutate(new KindOperation("compress"));
    }

    public bool Raycast(Vector3 origin, Vector3 direction, Vector3 cellSize, float distance, out CellHit hit)
    {
        Flush();
        var result = Query<CodecHit?>(
            new RaycastOperation(
                "raycast",
                Array(origin),
                Array(direction),
                Array(cellSize),
                float.IsPositiveInfinity(distance) ? null : distance
            )
        );
        hit = result is null
            ? default
            : new(Vector(result.Cell), Vector(result.Normal), result.Distance, result.Value.Value);
        return result is not null;
    }

    private void Flush()
    {
        if (_pending.Count == 0)
            return;
        try
        {
            var buffer = new ArrayBufferWriter<byte>();
            using (var writer = new Utf8JsonWriter(buffer))
            {
                writer.WriteStartObject();
                writer.WriteString("bytes", _bytes);
                writer.WritePropertyName("operation");
                writer.WriteStartObject();
                writer.WriteString("kind", "setBatch");
                writer.WritePropertyName("edits");
                writer.WriteStartArray();
                foreach (var edit in _pending)
                {
                    writer.WriteStartArray();
                    writer.WriteNumberValue(edit.X);
                    writer.WriteNumberValue(edit.Y);
                    writer.WriteNumberValue(edit.Z);
                    writer.WriteNumberValue(edit.Tile);
                    writer.WriteNumberValue(edit.Orientation);
                    writer.WriteEndArray();
                }
                writer.WriteEndArray();
                writer.WriteEndObject();
                writer.WriteEndObject();
            }
            _bytes = InvokeRaw<string>(Encoding.UTF8.GetString(buffer.WrittenSpan));
        }
        finally
        {
            _pending.Clear();
        }
    }

    private void Mutate(object operation) => _bytes = Query<string>(operation);

    private T Query<T>(object operation) =>
        InvokeRaw<T>(JsonSerializer.Serialize(new TileData3DRequest(_bytes, operation), Json));

    private static T InvokeRaw<T>(string requestJson) =>
        JsonSerializer.Deserialize<T>(
            EditorApi.InvokeRuntimeAdapter<string>(
                RouteIds.EDITOR_SESSION_TILE_DATA_QUERY,
                EditorApi.Arg("dimension", "3d"),
                EditorApi.Arg("request", requestJson)
            ),
            Json
        )!;

    private static int[] Array(Vector3Int vector) => [vector.X, vector.Y, vector.Z];

    private static float[] Array(Vector3 vector) => [vector.X, vector.Y, vector.Z];

    private static Vector3Int Vector(int[] values) => new(values[0], values[1], values[2]);

    private readonly record struct PendingEdit(int X, int Y, int Z, int Tile, int Orientation);

    private sealed record TileData3DRequest(string? Bytes, object Operation);

    private sealed record KindOperation(string Kind);

    private sealed record CellOperation(string Kind, int[] Cell);

    private sealed record FillOperation(string Kind, int[] Position, int[] Size, int Tile, int Orientation);

    private sealed record ResizeOperation(string Kind, int[] Position, int[] Size);

    private sealed record RaycastOperation(
        string Kind,
        float[] Origin,
        float[] Direction,
        float[] CellSize,
        float? Distance
    );

    private sealed record CodecBounds(int[] Position, int[] Size);

    private sealed record CodecCell(int Tile, byte Orientation)
    {
        internal TileCell3D Value => new(Tile, new CellOrientation(Orientation));
    }

    private sealed record CodecHit(int[] Cell, int[] Normal, float Distance, CodecCell Value);
}
