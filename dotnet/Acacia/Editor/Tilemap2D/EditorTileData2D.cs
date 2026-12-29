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

    public byte[] ToBytes() => Convert.FromBase64String(_bytes!);

    public RectInt CellBounds
    {
        get
        {
            var bounds = Query<CodecBounds>(new KindOperation("bounds"));
            return new(Vector(bounds.Position), Vector(bounds.Size));
        }
    }

    public TileCell2D GetTile(Vector2Int cell) => Query<CodecCell>(new CellOperation("get", Array(cell))).Value;

    public void SetTile(Vector2Int cell, TileCell2D tile) =>
        Mutate(new SetOperation("set", Array(cell), tile.TileId, tile.Flips, tile.Tint));

    public void ResizeBounds(RectInt bounds) =>
        Mutate(new ResizeOperation("resize", Array(bounds.Position), Array(bounds.Size)));

    public void CompressBounds() => Mutate(new KindOperation("compress"));

    private void Mutate(object operation) => _bytes = Query<string>(operation);

    private T Query<T>(object operation) =>
        JsonSerializer.Deserialize<T>(
            EditorApi.InvokeRuntimeAdapter<string>(
                RouteIds.EDITOR_SESSION_TILE_DATA_QUERY,
                EditorApi.Arg("dimension", "2d"),
                EditorApi.Arg("request", JsonSerializer.Serialize(new TileData2DRequest(_bytes, operation), Json))
            ),
            Json
        )!;

    private static int[] Array(Vector2Int vector) => [vector.X, vector.Y];

    private static Vector2Int Vector(int[] values) => new(values[0], values[1]);

    private sealed record TileData2DRequest(string? Bytes, object Operation);

    private sealed record KindOperation(string Kind);

    private sealed record CellOperation(string Kind, int[] Cell);

    private sealed record SetOperation(string Kind, int[] Cell, int Tile, byte Flips, byte Tint);

    private sealed record ResizeOperation(string Kind, int[] Position, int[] Size);

    private sealed record CodecBounds(int[] Position, int[] Size);

    private sealed record CodecCell(int Tile, byte Flips, byte Tint)
    {
        internal TileCell2D Value => TileCell2D.FromNative(Tile, Flips, Tint);
    }
}
