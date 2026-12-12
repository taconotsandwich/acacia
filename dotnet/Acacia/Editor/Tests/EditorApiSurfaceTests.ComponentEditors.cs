using System.Numerics;
using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Cameras2D;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void ComponentEditor_RunsItsHooksOnTypedFields()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(CameraFollowTestEditor).Assembly.Location });
        session.Invoke(() =>
        {
            var declaration = Assert.Single(
                session.Declarations.ComponentEditors,
                editor => editor.EditorType == typeof(CameraFollowTestEditor).FullName);
            ComponentEditorReply Run(string hook, string? changed, float x, float y, float damping) =>
                session.ComponentEditors.Run(new ComponentEditorRequest(
                    hook,
                    declaration.ComponentType,
                    changed,
                    new JsonObject { ["Offset"] = new JsonArray(x, y), ["Damping"] = damping }));

            var added = Run(ComponentEditorRequest.AddedHook, null, 1, 0, 12);
            Assert.Equal(new[] { new ComponentFieldEdit("Offset", "1,2") }, added.Edits);
            Assert.Null(added.Refusal);

            var accepted = Run(ComponentEditorRequest.ValidateHook, "Damping", 1, 2, 4);
            Assert.Empty(accepted.Edits);
            Assert.Null(accepted.Refusal);

            var refused = Run(ComponentEditorRequest.ValidateHook, "Damping", 1, 2, -1);
            Assert.Empty(refused.Edits);
            Assert.Equal(new ComponentEditorRefusal("Damping must not be negative.", Fixed: false), refused.Refusal);

            var fixedUp = Run(ComponentEditorRequest.ValidateHook, "Damping", 1, 2, 500);
            Assert.Equal(new[] { new ComponentFieldEdit("Damping", "100") }, fixedUp.Edits);
            Assert.Equal(new ComponentEditorRefusal("Damping is capped at 100.", Fixed: true), fixedUp.Refusal);

            var changed = Run(ComponentEditorRequest.ChangedHook, "Damping", 1, 2, 0);
            Assert.Equal(new[] { new ComponentFieldEdit("Offset", "0,0") }, changed.Edits);
            Assert.Empty(Run(ComponentEditorRequest.ChangedHook, "Offset", 1, 2, 0).Edits);
        });
    }

    [Fact]
    public void ComponentEditor_BuildsItsInspectorGuiPerSection()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(InspectorGuiTurretEditor).Assembly.Location });
        session.Invoke(() =>
        {
            string Edited(Type editor) => Assert.Single(
                session.Declarations.ComponentEditors,
                declaration => declaration.EditorType == editor.FullName).ComponentType;
            ComponentEditorSection Section(string id, Type editor) => new(id, "node", ["node"], Edited(editor));
            var turret = Section("turret", typeof(InspectorGuiTurretEditor));
            var camera = Section("camera", typeof(CameraFollowTestEditor));
            var broken = Section("broken", typeof(InspectorGuiBrokenEditor));

            var shown = session.ComponentEditors.Show(new[] { turret, camera, broken });
            Assert.Equal(
                new (string, string?, string?)[]
                {
                    ("turret", "Editor/Turret.html", ComponentEditorGuiLayout.AfterDocument),
                    ("camera", null, ComponentEditorGuiLayout.BeforeDocument),
                    ("broken", null, ComponentEditorGuiLayout.BeforeDocument),
                },
                shown.Select(layout => (layout.Id, layout.Document, layout.DefaultFields)));
            Assert.Equal(3, shown.Select(layout => layout.Instance).Distinct().Count());

            var again = session.ComponentEditors.Show(new[] { turret, camera, broken });
            Assert.Equal(shown, again);

            session.ComponentEditors.Show(new[] { camera });
            var reshown = Assert.Single(session.ComponentEditors.Show(new[] { turret }));
            Assert.NotEqual(shown[0].Instance, reshown.Instance);

            // The editor that built both GUIs is the one its hooks run on.
            var added = session.ComponentEditors.Run(new ComponentEditorRequest(
                ComponentEditorRequest.AddedHook,
                turret.ComponentType,
                null,
                new JsonObject { ["Range"] = 0f }));
            Assert.Equal(new[] { new ComponentFieldEdit("Range", "2") }, added.Edits);
        });
    }

    [Fact]
    public void EditorPluginBootstrap_LoadsExplicitPluginAndDisablesIt()
    {
        System.Reflection.Assembly? pluginAssembly = null;
        int Counter(Type fixture, string property) =>
            (int)pluginAssembly!.GetType(fixture.FullName!)!.GetProperty(property)!.GetValue(null)!;

        using (var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(StartupPlugin).Assembly.Location }))
        {
            session.Invoke(() =>
            {
                pluginAssembly = session.BuildProcessorTypes
                    .Single(type => type.FullName == typeof(SampleBuildProcessor).FullName).Assembly;
                Assert.NotSame(typeof(StartupPlugin).Assembly, pluginAssembly);
                Assert.True(pluginAssembly.IsCollectible);
                Assert.Equal(1, Counter(typeof(StartupPlugin), nameof(StartupPlugin.EnableCount)));
                Assert.Equal(0, Counter(typeof(StartupPlugin), nameof(StartupPlugin.DisableCount)));
                Assert.Contains(session.Declarations.Commands, command => command.Id == StartupPlugin.CommandId);
                Assert.Contains(session.Declarations.MenuItems, menu => menu.CommandId == StartupPlugin.CommandId);
                Assert.Contains(
                    session.Declarations.Shortcuts, shortcut => shortcut.CommandId == StartupPlugin.CommandId);
                Assert.Contains(session.Declarations.Windows, window => window.Id == StartupPlugin.WindowId);
                Assert.Contains(
                    session.Declarations.NodeCreations, creation => creation.Id == StartupPlugin.CreateNodeId);
                Assert.Contains(session.Declarations.Tools, tool => tool.Id == StartupPlugin.ToolId);
                Assert.Contains(session.Declarations.AssetActions, action => action.Id == StartupPlugin.AssetActionId);
                Assert.Contains(
                    session.Declarations.AssetPreviewProviders, provider => provider.Id == "acacia.tests.preview");
                Assert.Contains(session.Declarations.Overlays, overlay => overlay.Id == StartupPlugin.OverlayId);
                Assert.Contains(
                    session.Declarations.ComponentEditors,
                    editor => editor.EditorType == typeof(CameraFollowTestEditor).FullName);
                Assert.Contains(
                    session.Declarations.BuildProcessors,
                    processor => processor.TypeName == typeof(SampleBuildProcessor).FullName);

                EditorCommands.Execute(StartupPlugin.CommandId);
                Assert.Equal(1, Counter(typeof(StartupPlugin), nameof(StartupPlugin.CommandCount)));

                session.Windows.OpenById(StartupPlugin.WindowId);
                Assert.Contains(StartupPlugin.WindowId, EditorWindowRegistry.GetOpenWindows());
                EditorWindowRegistry.Close(StartupPlugin.WindowId);
                Assert.DoesNotContain(StartupPlugin.WindowId, EditorWindowRegistry.GetOpenWindows());

                const string build = """
                    {"target":"macos","label":"macOS","profile":"dev","outputPath":"","startupNodeAsset":"","aot":false}
                    """;
                Assert.Empty(session.RunBuildProcessors($$"""{"stage":"preprocess","build":{{build}}}"""));
                Assert.Empty(session.RunBuildProcessors(
                    $$"""{"stage":"postprocess","build":{{build}}""" +
                    $$""","result":"succeeded","durationMs":125,"errors":[]}"""));
                Assert.Equal(1, Counter(typeof(SampleBuildProcessor), nameof(SampleBuildProcessor.PreprocessCalls)));
                Assert.Equal(1, Counter(typeof(SampleBuildProcessor), nameof(SampleBuildProcessor.PostprocessCalls)));

                Assert.Contains(
                    session.AssetPostprocessorTypes,
                    type => type.FullName == typeof(SampleAssetPostprocessor).FullName);
                Assert.Empty(session.RunAssetPostprocessors(
                    $$"""[{"kind":"imported","asset":"{{AssetId.New()}}","path":"assets/""" +
                    """first.test","oldPath":null},""" +
                    $$"""{"kind":"imported","asset":"{{AssetId.New()}}","path":"assets/""" +
                    """second.test","oldPath":null}]"""));
                Assert.Equal(
                    2, Counter(typeof(SampleAssetPostprocessor), nameof(SampleAssetPostprocessor.ImportedCount)));
            });
        }

        Assert.Equal(1, Counter(typeof(StartupPlugin), nameof(StartupPlugin.DisableCount)));
        Assert.True(Counter(typeof(StartupPlugin), nameof(StartupPlugin.DisableCommandCount)) > 0);
        Assert.Throws<EditorBridgeUnavailableException>(() => EditorCommands.GetRegisteredCommands());
    }

    [Fact]
    public void ComponentEditor_GivesFrameBoundsOnlyWhenItHasThem()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(FramedTestEditor).Assembly.Location });
        session.Invoke(() =>
        {
            ComponentEditorReply Frame(Type editor, JsonObject values) =>
                session.ComponentEditors.Run(new ComponentEditorRequest(
                    ComponentEditorRequest.FrameBoundsHook,
                    Assert.Single(
                        session.Declarations.ComponentEditors,
                        declaration => declaration.EditorType == editor.FullName).ComponentType,
                    null,
                    values));

            var unframed = Frame(
                typeof(CameraFollowTestEditor),
                new JsonObject { ["Offset"] = new JsonArray(1f, 2f), ["Damping"] = 3f });
            Assert.Null(unframed.FrameBounds);
            Assert.Empty(unframed.Edits);

            var framed = Frame(typeof(FramedTestEditor), new JsonObject { ["Size"] = new JsonArray(2f, 4f, 0f) });
            Assert.NotNull(framed.FrameBounds);
            Assert.Equal(new Vector3(0f, 2f, 0f), framed.FrameBounds.Value.Center);
            Assert.Equal(new Vector3(2f, 4f, 0f), framed.FrameBounds.Value.Size);
            Assert.Equal(new Vector3(-1f, 0f, 0f), framed.FrameBounds.Value.Min);
            Assert.Equal(new Vector3(1f, 4f, 0f), framed.FrameBounds.Value.Max);
            var wireJson = JsonNode.Parse(JsonSerializer.Serialize(framed, EditorPluginBootstrap.JsonOptions))!;
            Assert.Equal(-1f, wireJson["frameBounds"]!["min"]![0]!.GetValue<float>());
            Assert.Equal(4f, wireJson["frameBounds"]!["max"]![1]!.GetValue<float>());
            Assert.Empty(framed.Edits);
            Assert.Null(framed.Refusal);

            var setting = Assert.Throws<InvalidOperationException>(() =>
                Frame(typeof(FramedTestEditor), new JsonObject { ["Size"] = new JsonArray(0f, 0f, 0f) }));
            Assert.Contains("GetFrameBounds may not set fields", setting.Message);
        });
    }

    [Fact]
    public void InspectorTarget_NamesFieldsOnTheScriptWithoutConstructingIt()
    {
        var values = new JsonObject
        {
            ["Offset"] = new JsonArray(1.5f, -2f),
            ["Damping"] = 3,
        };
        var target = new InspectorTarget<CameraFollow2D>(values);

        Assert.Equal(new Vector2(1.5f, -2f), target.Get(s => s.Offset));
        Assert.Equal(3f, target.Get(s => s.Damping));
        Assert.Equal(new PropertyPath("Offset"), target.Path(s => s.Offset));

        target.Set(s => s.Damping, 0.25f);
        target.Set(s => s.Damping, 0.5f);
        Assert.Equal(0.5f, target.Get(s => s.Damping));
        Assert.Equal(
            new[] { new ComponentFieldEdit("Damping", "0.5") },
            target.Reply(null).Edits);

        Assert.Throws<ArgumentException>(() => target.Get(s => s.Damping * 2));
        var missing = Assert.Throws<ArgumentException>(() => target.Get(s => s.Target));
        Assert.Contains("no serialized field 'Target'", missing.Message);
        Assert.Throws<ArgumentOutOfRangeException>(() => target.Set(s => s.Damping, float.NaN));

        target.ReadOnly = true;
        Assert.Throws<InvalidOperationException>(() => target.Set(s => s.Damping, 1f));
    }

    [Fact]
    public void ComponentEditorRegistry_PrefersProjectOverPackageOverEngine()
    {
        static ComponentEditorEntry Entry(string componentType, string editorType) =>
            new(componentType, editorType, () => new CameraFollowTestEditor());

        var registry = ComponentEditorRegistry.Create(
            new (ComponentEditorLevel Level, string Assembly, IReadOnlyList<ComponentEditorEntry> Editors)[]
            {
                (ComponentEditorLevel.Engine, "Engine", [Entry("a", "EngineA"), Entry("b", "EngineB"), Entry("c", "EngineC")]),
                (ComponentEditorLevel.Package, "PackageOne", [Entry("b", "PackageOneB"), Entry("c", "PackageOneC")]),
                (ComponentEditorLevel.Package, "PackageTwo", [Entry("c", "PackageTwoC")]),
                (ComponentEditorLevel.Project, "Project", [Entry("c", "ProjectC")]),
            },
            []);
        Assert.Equal(
            new[]
            {
                new ComponentEditorDeclaration("a", "EngineA", "engine", false),
                new ComponentEditorDeclaration("b", "PackageOneB", "package", false),
                new ComponentEditorDeclaration("c", "ProjectC", "project", false),
            },
            registry.Declarations);

        var error = Assert.Throws<InvalidOperationException>(() => ComponentEditorRegistry.Create(
            new (ComponentEditorLevel Level, string Assembly, IReadOnlyList<ComponentEditorEntry> Editors)[]
            {
                (ComponentEditorLevel.Engine, "Engine", [Entry("b", "EngineB")]),
                (ComponentEditorLevel.Package, "PackageOne", [Entry("b", "PackageOneB")]),
                (ComponentEditorLevel.Package, "PackageTwo", [Entry("b", "PackageTwoB")]),
            },
            []));
        Assert.Equal(
            "'PackageOneB' (PackageOne) and 'PackageTwoB' (PackageTwo) both edit 'b' at the package level; " +
            "one ComponentEditor<T> per component type may be declared there.",
            error.Message);
    }
}

public sealed class CameraFollowTestEditor : ComponentEditor<CameraFollow2D>
{
    protected override void OnAdded(InspectorTarget<CameraFollow2D> target) =>
        target.Set(s => s.Offset, target.Get(s => s.Offset) + new Vector2(0, 2));

    protected override ValidationResult Validate(InspectorTarget<CameraFollow2D> target, PropertyPath changed)
    {
        var damping = target.Get(s => s.Damping);
        if (damping < 0)
        {
            return ValidationResult.Refuse("Damping must not be negative.");
        }

        return damping > 100
            ? ValidationResult.Refuse("Damping is capped at 100.", () => target.Set(s => s.Damping, 100f))
            : ValidationResult.Ok;
    }

    protected override void OnChanged(InspectorTarget<CameraFollow2D> target, PropertyPath changed)
    {
        if (changed == target.Path(s => s.Damping) && target.Get(s => s.Damping) == 0)
        {
            target.Set(s => s.Offset, Vector2.Zero);
        }
    }
}

/// <summary>The script the frame bounds fixture edits; abstract, so nothing registers it.</summary>
public abstract class FramedTestScript : AcaciaScript
{
    public Vector3 Size;
}

/// <summary>
/// Frames its node by a box of the script's <c>Size</c> standing on the
/// node's origin; with no size it tries to give itself one, which it may not.
/// </summary>
public sealed class FramedTestEditor : ComponentEditor<FramedTestScript>
{
    protected override Aabb3D? GetFrameBounds(InspectorTarget<FramedTestScript> target)
    {
        var size = target.Get(s => s.Size);
        if (size == Vector3.Zero)
        {
            target.Set(s => s.Size, Vector3.One);
        }

        return Aabb3D.FromCenterSize(new Vector3(0, size.Y / 2, 0), size);
    }

    [Fact]
    public void ComponentEditorRegistry_DeclaresWhichEditorsAndDrawersSupportMultiEdit()
    {
        var registry = ComponentEditorRegistry.Create(
            new (ComponentEditorLevel Level, string Assembly, IReadOnlyList<ComponentEditorEntry> Editors)[]
            {
                (ComponentEditorLevel.Project, "Project",
                [
                    new("multi", "MultiEdit", () => new MultiEditTestEditor()),
                    new("single", "Single", () => new CameraFollowTestEditor()),
                ]),
            },
            new (ComponentEditorLevel Level, string Assembly, IReadOnlyList<FieldDrawerEntry> Drawers)[]
            {
                (ComponentEditorLevel.Project, "Project",
                [
                    new("multi", "MultiEdit", () => new MultiEditTestDrawer()),
                    new("single", "Single", () => new SliderTestDrawer()),
                ]),
            });

        Assert.Equal(
            new[]
            {
                new ComponentEditorDeclaration("multi", "MultiEdit", "project", true),
                new ComponentEditorDeclaration("single", "Single", "project", false),
            },
            registry.Declarations);
        Assert.Equal(
            new[]
            {
                new FieldDrawerDeclaration("multi", "MultiEdit", "project", true),
                new FieldDrawerDeclaration("single", "Single", "project", false),
            },
            registry.FieldDrawerDeclarations);
    }
}
