using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    private const string TerrainOverlay = "acacia.terrain2d.point";
    private const string TerrainTool = "acacia.terrain2d.shape";
    private const string TerrainCreation = "Create/2D/Terrain 2D (Closed)";
    private const string TilemapOverlay = "acacia.tilemap3d.palette";
    private const string TilemapTool = "acacia.tilemap3d.paint";
    private const string TilemapCreation = "Create/3D/Tilemap 3D";
    private const string TilesetAction = "Assets/Create Tileset 3D From Model";
    private const string CoreMenuCommand = "menu:Managed/Show Managed Editor Info";

    [Fact]
    public void EditorPluginBootstrap_LeavesOutSurfacesOfPackagesTheProjectDoesNotEnable()
    {
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(Array.Empty<string>());

        Assert.DoesNotContain(declarations.Overlays, overlay => overlay.Id is TerrainOverlay or TilemapOverlay);
        Assert.DoesNotContain(declarations.Tools, tool => tool.Id is TerrainTool or TilemapTool);
        Assert.DoesNotContain(declarations.NodeCreations, creation => creation.MenuPath is TerrainCreation or TilemapCreation);
        Assert.DoesNotContain(declarations.AssetActions, action => action.MenuPath == TilesetAction);
        AssertCoreSurfaces(declarations);
    }

    [Fact]
    public void EditorPluginBootstrap_DeclaresSurfacesOfEnabledPackages()
    {
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(
            Array.Empty<string>(),
            enginePackages: ["acacia-terrain2d", "acacia-tilemap3d"]);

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
    public void EditorPluginBootstrap_DeclaresOnlyTheEnabledPackagesSurfaces()
    {
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(
            Array.Empty<string>(),
            enginePackages: ["acacia-terrain2d"]);

        Assert.Contains(declarations.Overlays, overlay => overlay.Id == TerrainOverlay);
        Assert.Contains(declarations.Tools, tool => tool.Id == TerrainTool);
        Assert.Contains(declarations.NodeCreations, creation => creation.MenuPath == TerrainCreation);
        Assert.DoesNotContain(declarations.Overlays, overlay => overlay.Id == TilemapOverlay);
        Assert.DoesNotContain(declarations.Tools, tool => tool.Id == TilemapTool);
        Assert.DoesNotContain(declarations.NodeCreations, creation => creation.MenuPath == TilemapCreation);
        AssertCoreSurfaces(declarations);
    }

    [Fact]
    public void EditorDeclarationTable_AdmitsWhenEveryClauseHasAnEnabledPackage()
    {
        var filtered = EditorDeclarationTable.Read(
            typeof(EditorDeclarationTable).Assembly,
            new HashSet<string>(StringComparer.Ordinal) { "a", "c" })!;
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
