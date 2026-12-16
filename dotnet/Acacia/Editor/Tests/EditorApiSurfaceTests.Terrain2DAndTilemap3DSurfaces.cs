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
}
