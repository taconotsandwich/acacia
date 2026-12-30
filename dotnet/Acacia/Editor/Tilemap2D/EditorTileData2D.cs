using System.Buffers;
using System.Text;
using System.Text.Json;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap2D;

namespace Acacia.Editor.Tilemap2D;

internal sealed class EditorTileData2D : ITileData2D
{
    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
    };
    private readonly List<PendingEdit> _pending = [];
    private string? _bytes;

    internal EditorTileData2D(byte[]? source)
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

    public RectInt CellBounds
    {
        get
        {
            Flush();
            var bounds = Query<CodecBounds>(new KindOperation("bounds"));
            return new(Vector(bounds.Position), Vector(bounds.Size));
        }
    }

    public TileCell2D GetTile(Vector2Int cell)
    {
        Flush();
        return Query<CodecCell>(new CellOperation("get", Array(cell))).Value;
    }

    public void SetTile(Vector2Int cell, TileCell2D tile) =>
        _pending.Add(new(cell.X, cell.Y, tile.TileId, tile.Flips, tile.Tint));

    public void ResizeBounds(RectInt bounds)
    {
        Flush();
        Mutate(new ResizeOperation("resize", Array(bounds.Position), Array(bounds.Size)));
    }

    public void CompressBounds()
    {
        Flush();
        Mutate(new KindOperation("compress"));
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
                    writer.WriteNumberValue(edit.Tile);
                    writer.WriteNumberValue(edit.Flips);
                    writer.WriteNumberValue(edit.Tint);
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
        InvokeRaw<T>(JsonSerializer.Serialize(new TileData2DRequest(_bytes, operation), Json));

    private static T InvokeRaw<T>(string requestJson) =>
        JsonSerializer.Deserialize<T>(
            EditorApi.InvokeRuntimeAdapter<string>(
                RouteIds.EDITOR_SESSION_TILE_DATA_QUERY,
                EditorApi.Arg("dimension", "2d"),
                EditorApi.Arg("request", requestJson)
            ),
            Json
        )!;

    private static int[] Array(Vector2Int vector) => [vector.X, vector.Y];

    private static Vector2Int Vector(int[] values) => new(values[0], values[1]);

    private readonly record struct PendingEdit(int X, int Y, int Tile, byte Flips, byte Tint);

    private sealed record TileData2DRequest(string? Bytes, object Operation);

    private sealed record KindOperation(string Kind);

    private sealed record CellOperation(string Kind, int[] Cell);

    private sealed record ResizeOperation(string Kind, int[] Position, int[] Size);

    private sealed record CodecBounds(int[] Position, int[] Size);

    private sealed record CodecCell(int Tile, byte Flips, byte Tint)
    {
        internal TileCell2D Value => TileCell2D.FromNative(Tile, Flips, Tint);
    }
}
