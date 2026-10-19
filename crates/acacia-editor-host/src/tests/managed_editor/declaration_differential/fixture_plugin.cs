using System.Numerics;
using Acacia.Editor;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Cameras2D;

namespace AcaciaEditorHostFixture;

/// <summary>
/// The C# half of the declaration differential: one declaration of each of the
/// twelve kinds, carrying the same ids, titles, categories, paths, orders and
/// shortcut strings as the Rust fixture plugin in
/// <c>src/tests/managed_editor/rust_producer</c>.
/// </summary>
public sealed class FixturePlugin : EditorPlugin
{
    public override void OnEnable(EditorPluginContext editor)
    {
        editor.Windows.Register(
            new EditorWindowDescriptor(
                "fixture.window.notes",
                "Fixture Notes",
                "Fixture",
                DockArea.Right),
            () => new FixtureWindow());
        editor.Commands.Register(
            new CommandDescriptor(
                "fixture.command.clear",
                "Clear Fixture Notes",
                "Fixture",
                "Clear the fixture notes window"),
            _ => { });
        editor.Menus.Add(new MenuItemDescriptor("Fixture/Clear Notes", "fixture.command.clear", 10));
        editor.Shortcuts.Bind(new ShortcutBinding("fixture.command.clear", "Ctrl+Shift+K"));
        editor.Creation.RegisterNode(new NodeCreationDescriptor(
            "fixture.create.sprite",
            "Create/Fixture Sprite",
            "Fixture Sprite",
            NodeDimension.D2,
            new[] { new ComponentTypeRef("FixtureSprite", "Fixture Sprite") },
            "photo",
            20,
            NodeCreationPlacement.None));
        editor.Viewports.RegisterTool(new EditorToolDescriptor(
            "fixture.tool.move",
            "Fixture Move",
            ViewportTool.Move,
            EditorTargetDimensions.D2,
            "move",
            30));
        editor.Assets.RegisterAction(
            new AssetActionDescriptor(
                "fixture.asset.reimport",
                "Fixture/Reimport",
                "Reimport",
                new[] { ".png" },
                "reimport",
                40),
            _ => { });
        editor.Assets.RegisterPreviewProvider(() => new FixturePreviewProvider());
        editor.Viewports.RegisterOverlay(
            new EditorOverlayDescriptor("fixture.overlay.stats", "Fixture Stats", ViewportMode.World, 60),
            () => new FixtureOverlay());
        editor.Build.RegisterProcessor(() => new global::Fixture.Build.StripDebugSymbols());
    }

    public override void OnDisable(EditorPluginContext editor)
    {
    }
}

public static class FixtureHooks
{
    [OnCodeInitializing]
    public static void Initialize()
    {
    }
}

public sealed class FixtureWindow : EditorWindow
{
}

public sealed class FixtureOverlay : EditorOverlay
{
}

public sealed class FixtureCameraFollowEditor : ComponentEditor<CameraFollow2D>
{
    protected override void OnAdded(InspectorTarget<CameraFollow2D> target) =>
        target.Set(s => s.Offset, new Vector2(0, 2));

    protected override ValidationResult Validate(InspectorTarget<CameraFollow2D> target, PropertyPath changed) =>
        target.Get(s => s.Damping) > 100
            ? ValidationResult.Refuse("Damping is capped at 100.", () => target.Set(s => s.Damping, 100f))
            : ValidationResult.Ok;

    protected override void OnChanged(InspectorTarget<CameraFollow2D> target, PropertyPath changed)
    {
        if (changed == target.Path(s => s.Damping))
        {
            target.Set(s => s.Offset, Vector2.Zero);
        }
    }
}

public sealed class FixturePreviewProvider : AssetPreviewProvider
{
    public override AssetPreviewProviderDescriptor Descriptor =>
        new("fixture.preview.png", "Fixture Preview", new[] { ".png" }, 50);

    public override AssetPreview CreatePreview(AssetInfo asset) => new(asset.Id, 0, 0, null);
}
