using Acacia.Editor.CompilerServices;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    private const string TerrainOverlay = "acacia.terrain2d.point";
    private const string TerrainTool = "acacia.terrain2d.shape";
    private const string Terrain3DTool = "acacia.terrain3d.sculpt";
    private const string TerrainCreation = "Create/2D/Terrain 2D (Closed)";
    private const string TilemapOverlay = "acacia.tilemap.palette";
    private const string Tilemap2DTool = "acacia.tilemap2d.paint";
    private const string Tilemap2DCreation = "Create/2D/Tilemap 2D";
    private const string TilemapTool = "acacia.tilemap3d.paint";
    private const string TilemapCreation = "Create/3D/Tilemap 3D";
    private const string TilesetAction = "Assets/Create Tileset 3D From Model";
    private const string CoreMenuCommand = "menu:Managed/Show Managed Editor Info";

    [Fact]
    public void EditorPluginBootstrap_LeavesOutSurfacesOfPackagesTheProjectDoesNotEnable()
    {
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(Array.Empty<string>());

        Assert.DoesNotContain(declarations.Overlays, overlay => overlay.Id is TerrainOverlay or TilemapOverlay);
        Assert.DoesNotContain(declarations.Tools, tool =>
            tool.Id is TerrainTool or Terrain3DTool or Tilemap2DTool or TilemapTool
        );
        Assert.DoesNotContain(declarations.NodeCreations, creation =>
            creation.MenuPath is TerrainCreation or Tilemap2DCreation or TilemapCreation
        );
        Assert.DoesNotContain(declarations.AssetActions, action => action.MenuPath == TilesetAction);
        AssertCoreSurfaces(declarations);
    }

    [Fact]
    public void EditorDeclarationTable_AdmitsWhenEveryClauseHasAnEnabledPackage()
    {
        var filtered = EditorDeclarationTable.Read(
            typeof(EditorDeclarationTable).Assembly,
            new HashSet<string>(StringComparer.Ordinal) { "a", "c" }
        )!;
        var unfiltered = EditorDeclarationTable.Read(typeof(EditorDeclarationTable).Assembly, null)!;

        Assert.True(filtered.Admits("a"));
        Assert.True(filtered.Admits("b|a,c"));
        Assert.False(filtered.Admits("b"));
        Assert.False(filtered.Admits("a,b"));
        Assert.True(unfiltered.Admits("b"));
    }

    private static void AssertCoreSurfaces(EditorStartupDeclarations declarations)
    {
        Assert.Contains(declarations.Commands, command => command.Id == CoreMenuCommand);
        Assert.Contains(declarations.MenuItems, item => item.CommandId == CoreMenuCommand);
        Assert.Contains(declarations.NodeCreations, creation => creation.Id == "acacia.create.general");
    }
}
