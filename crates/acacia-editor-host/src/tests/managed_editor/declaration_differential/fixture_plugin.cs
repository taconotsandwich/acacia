using System.Numerics;
using Acacia.Editor;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.Inspection;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Cameras2D;

namespace AcaciaEditorHostFixture;

public sealed class FixtureRangeAttribute : InspectorAttribute { }

[CustomFieldDrawer(typeof(FixtureRangeAttribute))]
public sealed class FixtureFieldDrawer : FieldDrawer { }

/// <summary>
/// The C# half of the declaration differential: one declaration of each of the
/// kinds, carrying the same ids, titles, categories, paths, orders and
/// shortcut strings as the Rust fixture plugin in
/// <c>src/tests/managed_editor/rust_producer</c>. The hook is the hooks kind's
/// declaration and registers eight of the others; the tool, the gizmo drawer,
/// the overlay and the settings page are declared by their attributes, and the
/// component editor by its base class.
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
    }

    [DrawGizmo(GizmoType.Selected | GizmoType.NotSelected)]
    public static void DrawRange(GizmoTarget<FixtureTurret> target, GizmoType type)
    {
    }
}

/// <summary>The script the fixture's gizmo drawer draws for; abstract, so nothing registers it.</summary>
public abstract class FixtureTurret : AcaciaScript
{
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

[Overlay("fixture.overlay.stats", Title = "Fixture Stats", DefaultDisplay = true)]
public sealed class FixtureOverlay : EditorOverlay
{
}

[SettingsPage("Project/Fixture", Scope = SettingsScope.User, Keywords = new[] { "fixture", "notes" })]
public sealed class FixtureSettings : SettingsPage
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
        new("fixture.preview.png", "Fixture Preview", new[] { ".png" }, 50, new[] { "FixtureData" });

    public override AssetPreviewAnswer Open(AssetPreviewRequest request) => AssetPreviewAnswer.Ready(request.Request);

    public override AssetPreviewAnswer Poll(ulong request) => AssetPreviewAnswer.Ready(request);

    public override void Release(ulong request)
    {
    }
}
