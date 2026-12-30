using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void EditorPluginBootstrap_DeclaresTilemap2DSurfacesWithoutTilemap3D()
    {
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(
            Array.Empty<string>(),
            enginePackages: ["acacia-tilemap"]
        );

        Assert.Contains(declarations.Overlays, overlay => overlay.Id == TilemapOverlay);
        Assert.Contains(declarations.Tools, tool => tool.Id == Tilemap2DTool);
        Assert.Contains(declarations.NodeCreations, creation => creation.MenuPath == Tilemap2DCreation);
        Assert.DoesNotContain(declarations.Tools, tool => tool.Id == TilemapTool);
        Assert.DoesNotContain(declarations.NodeCreations, creation => creation.MenuPath == TilemapCreation);
        Assert.DoesNotContain(declarations.AssetActions, action => action.MenuPath == TilesetAction);
        AssertCoreSurfaces(declarations);
    }
}
