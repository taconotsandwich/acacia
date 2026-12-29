using Acacia.Editor.Inspection;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void EditorPluginBootstrap_LoadsStartupDeclarations()
    {
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(
            Array.Empty<string>(),
            enginePackages: ["acacia-terrain2d"]
        );

        Assert.Contains(declarations.LoadedPluginAssemblies, assembly => assembly == "Acacia.Editor");
        Assert.Contains(declarations.NodeCreations, creation => creation.Id == "acacia.create.general");
        Assert.Contains(declarations.NodeCreations, creation => creation.Id == "acacia.create.camera2d");
        var uiImage = Assert.Single(declarations.NodeCreations, creation => creation.Id == "acacia.create.ui.image");
        Assert.Equal(ComponentTypes.UICanvasKey, Assert.Single(uiImage.Components).StableId);
        Assert.DoesNotContain(declarations.NodeCreations, creation =>
            creation.Components.Any(component => component.StableId == "UIElement")
        );
        var shape = Assert.Single(declarations.Tools, tool => tool.Id == "acacia.terrain2d.shape");
        Assert.True(shape.Engine);
        Assert.Equal("builtin:shape-edit", shape.Icon);
        Assert.Equal("acacia.terrain.Terrain2D", shape.ComponentTarget);
    }

    [Fact]
    public void EditorPluginBootstrap_DeclaresOnlyTheEnabledPackagesSurfaces()
    {
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(
            Array.Empty<string>(),
            enginePackages: ["acacia-terrain2d"]
        );

        Assert.Contains(declarations.Overlays, overlay => overlay.Id == TerrainOverlay);
        Assert.Contains(declarations.Tools, tool => tool.Id == TerrainTool);
        Assert.Contains(declarations.NodeCreations, creation => creation.MenuPath == TerrainCreation);
        Assert.DoesNotContain(declarations.Overlays, overlay => overlay.Id == TilemapOverlay);
        Assert.DoesNotContain(declarations.Tools, tool => tool.Id == TilemapTool);
        Assert.DoesNotContain(declarations.NodeCreations, creation => creation.MenuPath == TilemapCreation);
        AssertCoreSurfaces(declarations);
    }
}
