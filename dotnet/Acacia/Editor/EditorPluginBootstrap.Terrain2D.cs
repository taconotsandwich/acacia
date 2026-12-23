using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Editor.Terrain2D;

namespace Acacia.Editor;

internal static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static byte[]? _terrainToolResponse;

    [UnmanagedCallersOnly(EntryPoint = nameof(InvokeTerrain2DShapeTool))]
    public static unsafe int InvokeTerrain2DShapeTool(byte* request, int length, byte* output, int capacity)
    {
        if (request is not null)
        {
            _terrainToolResponse = null;
            if (length < 0)
                return ToolFailed(new ArgumentException("Invalid terrain tool request length."));
            var bytes = new ReadOnlySpan<byte>(request, length).ToArray();
            return InvokeStartupTool(null, 0, (_, _) =>
            {
                var fields = JsonSerializer.Deserialize<EditorHostWireValue>(bytes)!.AsObject();
                var api = fields["api"].AsString();
                var arguments = fields["arguments"].AsObject();
                var active = Terrain2DShapeTool.Active;
                if (api == RouteIds.EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_GET_STATE)
                {
                    _terrainToolResponse = JsonSerializer.SerializeToUtf8Bytes(
                        new
                        {
                            active = active is not null,
                            selectedPoints = active?.SelectedPoints ?? Array.Empty<int>(),
                        }
                    );
                }
                else if (api == RouteIds.EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT)
                {
                    if (active is null)
                        throw new InvalidOperationException("The terrain shape tool is not active.");
                    active.SetSelectedPoint(
                        checked((int)arguments["index"].AsI64()),
                        NativeEditorHostWire.SplinePoint2DValue(arguments["point"]),
                        NativeEditorHostWire.ShapePointStyleValue(arguments["style"])
                    );
                    _terrainToolResponse = "null"u8.ToArray();
                }
                else
                    throw new ArgumentException("Unknown terrain tool operation.");
                return _terrainToolResponse.Length;
            });
        }
        var response = _terrainToolResponse;
        _terrainToolResponse = null;
        if (output is null || response is null || capacity < response.Length)
            return ToolFailed(new ArgumentException("Terrain tool response was read without a request."));
        response.CopyTo(new Span<byte>(output, capacity));
        return response.Length;
    }
}
