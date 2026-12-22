using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Editor.Tilemap3D;

namespace Acacia.Editor;

internal static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static byte[]? _tilemapBrushResponse;

    [UnmanagedCallersOnly(EntryPoint = nameof(InvokeTilemap3DBrush))]
    public static unsafe int InvokeTilemap3DBrush(byte* request, int length, byte* output, int capacity)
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
                var brush = Tilemap3DBrush.Current;
                if (api == RouteIds.EDITOR_SESSION_TILEMAP3D_BRUSH_SET_STATE)
                {
                    var state = fields["arguments"].AsObject()["state"].AsObject();
                    brush.Apply(
                        checked((int)state["tileId"].AsI64()),
                        checked((int)state["orientation"].AsI64()),
                        checked((int)state["mode"].AsI64()),
                        checked((int)state["floorAxis"].AsI64()),
                        checked((int)state["floorLevel"].AsI64())
                    );
                }
                else if (api != RouteIds.EDITOR_SESSION_TILEMAP3D_BRUSH_GET_STATE)
                    throw new ArgumentException("Unknown tilemap brush operation.");
                _tilemapBrushResponse = JsonSerializer.SerializeToUtf8Bytes(
                    new
                    {
                        tileId = brush.TileId,
                        orientation = brush.Orientation.Index,
                        mode = (int)brush.Mode,
                        floorAxis = (int)brush.FloorAxis,
                        floorLevel = brush.FloorLevel,
                    }
                );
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
