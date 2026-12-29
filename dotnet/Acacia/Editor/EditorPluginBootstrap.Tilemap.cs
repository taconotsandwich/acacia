using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Editor.Tilemap;

namespace Acacia.Editor;

internal static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static byte[]? _tilemapBrushResponse;

    [UnmanagedCallersOnly(EntryPoint = nameof(InvokeTilemapBrush))]
    public static unsafe int InvokeTilemapBrush(byte* request, int length, byte* output, int capacity)
    {
        if (request is not null)
        {
            _tilemapBrushResponse = null;
            if (length < 0)
                return ToolFailed(new ArgumentException("Invalid tilemap brush request length."));
            byte[] bytes = new ReadOnlySpan<byte>(request, length).ToArray();
            return InvokeStartupTool(null, 0, (_, _) =>
            {
                var fields = JsonSerializer.Deserialize<EditorHostWireValue>(bytes)!.AsObject();
                string api = fields["api"].AsString();
                var arguments = fields["arguments"].AsObject();
                string? dimension =
                    arguments.TryGetValue("dimension", out var dimValue)
                    && dimValue.Kind != EditorHostWireValueKind.Null
                        ? dimValue.AsString()
                        : null;
                var brush = TilemapBrush.Current;
                if (api == RouteIds.EDITOR_SESSION_TILEMAP_BRUSH_SET_STATE)
                {
                    var state = arguments["state"].AsObject();
                    int tileId = checked((int)state["tileId"].AsI64());
                    int mode = checked((int)state["mode"].AsI64());
                    int autoTileSet =
                        state.TryGetValue("autoTileSet", out var setVal) && setVal.Kind != EditorHostWireValueKind.Null
                            ? checked((int)setVal.AsI64())
                            : brush.AutoTileSet;
                    int autoTileTerrain =
                        state.TryGetValue("autoTileTerrain", out var terrainVal)
                        && terrainVal.Kind != EditorHostWireValueKind.Null
                            ? checked((int)terrainVal.AsI64())
                            : brush.AutoTileTerrain;
                    IReadOnlyDictionary<string, EditorHostWireValue>? transform =
                        state.TryGetValue("transform", out var transformVal)
                        && transformVal.Kind != EditorHostWireValueKind.Null
                            ? transformVal.AsObject()
                            : null;
                    brush.Apply(tileId, mode, autoTileSet, autoTileTerrain, dimension, transform);
                }
                else if (api != RouteIds.EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE)
                    throw new ArgumentException("Unknown tilemap brush operation.");
                _tilemapBrushResponse = JsonSerializer.SerializeToUtf8Bytes(brush.Snapshot(dimension));
                return _tilemapBrushResponse.Length;
            });
        }
        var response = _tilemapBrushResponse;
        _tilemapBrushResponse = null;
        if (output is null || response is null || capacity < response.Length)
            return ToolFailed(new ArgumentException("Tilemap brush response was read without a request."));
        response.CopyTo(new Span<byte>(output, capacity));
        return response.Length;
    }
}
