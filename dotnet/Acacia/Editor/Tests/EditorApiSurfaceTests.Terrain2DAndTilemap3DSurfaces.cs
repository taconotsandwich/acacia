using System.Text.Json;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void EditorPluginBootstrap_DeclaresSurfacesOfEnabledPackages()
    {
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(
            Array.Empty<string>(),
            enginePackages: ["acacia-terrain2d", "acacia-tilemap3d"]
        );

        Assert.Contains(declarations.Overlays, overlay => overlay.Id == TerrainOverlay);
        Assert.Contains(declarations.Overlays, overlay => overlay.Id == TilemapOverlay);
        Assert.Contains(declarations.Tools, tool => tool.Id == TerrainTool);
        Assert.Contains(declarations.Tools, tool => tool.Id == TilemapTool);
        Assert.Contains(declarations.NodeCreations, creation => creation.MenuPath == TerrainCreation);
        Assert.Contains(declarations.NodeCreations, creation => creation.MenuPath == TilemapCreation);
        Assert.Contains(declarations.AssetActions, action => action.MenuPath == TilesetAction);
        AssertCoreSurfaces(declarations);
    }

    [Fact]
    public void Package_tool_routes_dispatch_through_managed_route_host()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            Array.Empty<string>(),
            enginePackages: ["acacia-terrain2d", "acacia-tilemap3d"]
        );

        static JsonElement Dispatch(
            EditorPluginBootstrap.EditorPluginStartupSession startup,
            string api,
            object? arguments = null
        ) =>
            JsonSerializer.SerializeToElement(
                startup.DispatchRoute(JsonSerializer.Serialize(new { api, arguments = arguments ?? new { } })),
                EditorPluginBootstrap.JsonOptions
            );

        var shape = Dispatch(session, RouteIds.EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_GET_STATE);
        Assert.Equal(JsonValueKind.Null, shape.GetProperty("error").ValueKind);
        Assert.False(shape.GetProperty("value").GetProperty("active").GetBoolean());
        Assert.Empty(shape.GetProperty("value").GetProperty("selectedPoints").EnumerateArray());

        var brush = Dispatch(
            session,
            RouteIds.EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE,
            new { dimension = "3d" }
        );
        Assert.Equal(JsonValueKind.Null, brush.GetProperty("error").ValueKind);
        var brushValue = brush.GetProperty("value");
        Assert.True(brushValue.TryGetProperty("tileId", out _));
        Assert.True(brushValue.TryGetProperty("mode", out _));
        Assert.True(brushValue.TryGetProperty("transform", out _));
    }
}
