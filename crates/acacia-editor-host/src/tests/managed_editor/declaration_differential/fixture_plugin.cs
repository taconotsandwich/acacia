using Acacia.Editor;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.Inspection;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace AcaciaEditorHostFixture;

/// <summary>
/// The C# half of the declaration differential: one declaration of each of the
/// twelve kinds, carrying the same ids, titles, categories, paths, orders and
/// shortcut strings as the Rust fixture plugin in
/// <c>src/tests/managed_editor/rust_producer</c>. The hook is the hooks kind's
/// declaration and registers the other ten; the tool is declared by its
/// attribute.
/// </summary>
public static class FixtureHooks
{
    [OnCodeInitializing]
    public static void Initialize()
    {
        EditorWindowRegistry.Register(
            new EditorWindowDescriptor(
                "fixture.window.notes",
                "Fixture Notes",
                "Fixture",
                DockArea.Right),
            () => new FixtureWindow());
        EditorCommands.Register(
            new CommandDescriptor(
                "fixture.command.clear",
                "Clear Fixture Notes",
                "Fixture",
                "Clear the fixture notes window"),
            _ => { });
        EditorCommands.RegisterMenuItem(new MenuItemDescriptor("Fixture/Clear Notes", "fixture.command.clear", 10));
        EditorCommands.RegisterShortcut(new ShortcutBinding("fixture.command.clear", "Ctrl+Shift+K"));
        EditorCreateMenu.Register(new NodeCreationDescriptor(
            "fixture.create.sprite",
            "Create/Fixture Sprite",
            "Fixture Sprite",
            NodeDimension.D2,
            new[] { new ComponentTypeRef("FixtureSprite", "Fixture Sprite") },
            "photo",
            20,
            NodeCreationPlacement.None));
        AssetActionRegistry.Register(
            new AssetActionDescriptor(
                "fixture.asset.reimport",
                "Fixture/Reimport",
                "Reimport",
                new[] { ".png" },
                "reimport",
                40),
            _ => { });
        AssetPreviewProviderRegistry.Register(() => new FixturePreviewProvider());
        EditorOverlayRegistry.Register(
            new EditorOverlayDescriptor("fixture.overlay.stats", "Fixture Stats", ViewportMode.World, 60),
            () => new FixtureOverlay());
        InspectorEditorRegistry.Register(
            new InspectorEditorDescriptor(
                "fixture.inspector.sprite",
                new ComponentTypeRef("FixtureSprite", "Fixture Sprite"),
                "Fixture Sprite Inspector",
                70),
            () => new FixtureInspectorEditor());
        BuildPipeline.RegisterProcessor(() => new global::Fixture.Build.StripDebugSymbols());
    }
}

[EditorTool(
    "fixture.tool.move",
    Name = "Fixture Move",
    Dimensions = EditorTargetDimensions.D2,
    Icon = "assets/icons/fixture-move.png",
    Order = 30)]
public sealed class FixtureMoveTool : EditorTool
{
}

public sealed class FixtureWindow : EditorWindow
{
}

public sealed class FixtureOverlay : EditorOverlay
{
}

public sealed class FixtureInspectorEditor : InspectorEditor
{
    public override void OnInspectorGUI(InspectorContext context)
    {
    }
}

public sealed class FixturePreviewProvider : AssetPreviewProvider
{
    public override AssetPreviewProviderDescriptor Descriptor =>
        new("fixture.preview.png", "Fixture Preview", new[] { ".png" }, 50);

    public override AssetPreview CreatePreview(AssetInfo asset) => new(asset.Id, 0, 0, null);
}
