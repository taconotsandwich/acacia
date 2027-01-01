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
            new[] { typeof(CameraFollowTestEditor).Assembly.Location }
        );
        session.Invoke(() =>
        {
            var declaration = Assert.Single(session.Declarations.ComponentEditors, editor =>
                editor.EditorType == typeof(CameraFollowTestEditor).FullName
            );
            ComponentEditorReply Run(string hook, string? changed, float x, float y, float damping) =>
                session.ComponentEditors.Run(
                    new ComponentEditorRequest(
                        hook,
                        declaration.ComponentType,
                        changed,
                        new JsonObject { ["Offset"] = new JsonArray(x, y), ["Damping"] = damping }
                    )
                );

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
            new[] { typeof(InspectorGuiTurretEditor).Assembly.Location }
        );
        session.Invoke(() =>
        {
            string Edited(Type editor) =>
                Assert
                    .Single(session.Declarations.ComponentEditors, declaration =>
                        declaration.EditorType == editor.FullName
                    )
                    .ComponentType;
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
                shown.Select(layout => (layout.Id, layout.Document, layout.DefaultFields))
            );
            Assert.Equal(3, shown.Select(layout => layout.Instance).Distinct().Count());

            var again = session.ComponentEditors.Show(new[] { turret, camera, broken });
            Assert.Equal(shown, again);

            session.ComponentEditors.Show(new[] { camera });
            var reshown = Assert.Single(session.ComponentEditors.Show(new[] { turret }));
            Assert.NotEqual(shown[0].Instance, reshown.Instance);

            // The editor that built both GUIs is the one its hooks run on.
            var added = session.ComponentEditors.Run(
                new ComponentEditorRequest(
                    ComponentEditorRequest.AddedHook,
                    turret.ComponentType,
                    null,
                    new JsonObject { ["Range"] = 0f }
                )
            );
            Assert.Equal(new[] { new ComponentFieldEdit("Range", "2") }, added.Edits);
        });
    }

    [Fact]
    public void EditorPluginBootstrap_LoadsExplicitPluginAndDisablesIt()
    {
        System.Reflection.Assembly? pluginAssembly = null;
        int Counter(Type fixture, string property) =>
            (int)pluginAssembly!.GetType(fixture.FullName!)!.GetProperty(property)!.GetValue(null)!;

        using (
            var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
                new[] { typeof(StartupPlugin).Assembly.Location }
            )
        )
        {
            session.Invoke(() =>
            {
                pluginAssembly = session
                    .BuildProcessorTypes.Single(type => type.FullName == typeof(SampleBuildProcessor).FullName)
                    .Assembly;
                Assert.NotSame(typeof(StartupPlugin).Assembly, pluginAssembly);
                Assert.True(pluginAssembly.IsCollectible);
                Assert.Equal(1, Counter(typeof(StartupPlugin), nameof(StartupPlugin.EnableCount)));
                Assert.Equal(0, Counter(typeof(StartupPlugin), nameof(StartupPlugin.DisableCount)));
                Assert.Contains(session.Declarations.Commands, command => command.Id == StartupPlugin.CommandId);
                Assert.Contains(session.Declarations.MenuItems, menu => menu.CommandId == StartupPlugin.CommandId);
                Assert.Contains(session.Declarations.Shortcuts, shortcut =>
                    shortcut.CommandId == StartupPlugin.CommandId
                );
                Assert.Contains(session.Declarations.Windows, window => window.Id == StartupPlugin.WindowId);
                Assert.Contains(session.Declarations.NodeCreations, creation =>
                    creation.Id == StartupPlugin.CreateNodeId
                );
                Assert.Contains(session.Declarations.Tools, tool => tool.Id == StartupPlugin.ToolId);
                Assert.Contains(session.Declarations.AssetActions, action => action.Id == StartupPlugin.AssetActionId);
                Assert.Contains(session.Declarations.AssetPreviewProviders, provider =>
                    provider.Id == "acacia.tests.preview"
                );
                Assert.Contains(session.Declarations.Overlays, overlay => overlay.Id == StartupPlugin.OverlayId);
                Assert.Contains(session.Declarations.ComponentEditors, editor =>
                    editor.EditorType == typeof(CameraFollowTestEditor).FullName
                );
                Assert.Contains(session.Declarations.BuildProcessors, processor =>
                    processor.TypeName == typeof(SampleBuildProcessor).FullName
                );

                EditorCommands.Execute(StartupPlugin.CommandId);
                Assert.Equal(1, Counter(typeof(StartupPlugin), nameof(StartupPlugin.CommandCount)));

                session.Windows.OpenById(StartupPlugin.WindowId);
                Assert.Contains(StartupPlugin.WindowId, EditorWindowRegistry.GetOpenWindows());
                EditorWindowRegistry.Close(StartupPlugin.WindowId);
                Assert.DoesNotContain(StartupPlugin.WindowId, EditorWindowRegistry.GetOpenWindows());

                const string build = """
                    {"id":"dev","name":"macOS","target":"MacOS","configuration":"Debug","role":"client",
                    "outputPath":"","startupNodeAsset":"","development":true,"aot":false}
                    """;
                const string report = """
                    {"profile":"dev","result":"Succeeded","outputPath":"","durationMs":125.0,
                    "warnings":[],"errors":[]}
                    """;
                var buildProcessor = typeof(SampleBuildProcessor).FullName!;
                Assert.Empty(
                    session.RunBuildProcessors(
                        $$"""{"stage":"preprocess","build":{{build}},"processor":"{{buildProcessor}}"}"""
                    )
                );
                Assert.Empty(
                    session.RunBuildProcessors(
                        $$"""{"stage":"postprocess","report":{{report}},"processor":"{{buildProcessor}}"}"""
                    )
                );
                Assert.Equal(1, Counter(typeof(SampleBuildProcessor), nameof(SampleBuildProcessor.PreprocessCalls)));
                Assert.Equal(1, Counter(typeof(SampleBuildProcessor), nameof(SampleBuildProcessor.PostprocessCalls)));

                Assert.Contains(session.AssetPostprocessorTypes, type =>
                    type.FullName == typeof(SampleAssetPostprocessor).FullName
                );
                var assetPostprocessor = typeof(SampleAssetPostprocessor).FullName!;
                Assert.Empty(
                    session.RunAssetPostprocessors(
                        $$"""{"changes":[{"kind":"imported","asset":"{{AssetId.New()}}","path":"assets/"""
                            + """first.test","oldPath":null},"""
                            + $$"""{"kind":"imported","asset":"{{AssetId.New()}}","path":"assets/"""
                            + $$"""second.test","oldPath":null}],"processor":"{{assetPostprocessor}}"}"""
                    )
                );
                Assert.Equal(
                    2,
                    Counter(typeof(SampleAssetPostprocessor), nameof(SampleAssetPostprocessor.ImportedCount))
                );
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
            new[] { typeof(FramedTestEditor).Assembly.Location }
        );
        session.Invoke(() =>
        {
            ComponentEditorReply Frame(Type editor, JsonObject values) =>
                session.ComponentEditors.Run(
                    new ComponentEditorRequest(
                        ComponentEditorRequest.FrameBoundsHook,
                        Assert
                            .Single(session.Declarations.ComponentEditors, declaration =>
                                declaration.EditorType == editor.FullName
                            )
                            .ComponentType,
                        null,
                        values
                    )
                );

            var unframed = Frame(
                typeof(CameraFollowTestEditor),
                new JsonObject { ["Offset"] = new JsonArray(1f, 2f), ["Damping"] = 3f }
            );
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
                Frame(typeof(FramedTestEditor), new JsonObject { ["Size"] = new JsonArray(0f, 0f, 0f) })
            );
            Assert.Contains("GetFrameBounds may not set fields", setting.Message);
        });
    }

    [Fact]
    public void InspectorTarget_NamesFieldsOnTheScriptWithoutConstructingIt()
    {
        var values = new JsonObject { ["Offset"] = new JsonArray(1.5f, -2f), ["Damping"] = 3 };
        var target = new InspectorTarget<CameraFollow2D>(values);

        Assert.Equal(new Vector2(1.5f, -2f), target.Get(s => s.Offset));
        Assert.Equal(3f, target.Get(s => s.Damping));
        Assert.Equal(new PropertyPath("Offset"), target.Path(s => s.Offset));

        target.Set(s => s.Damping, 0.25f);
        target.Set(s => s.Damping, 0.5f);
        Assert.Equal(0.5f, target.Get(s => s.Damping));
        Assert.Equal(new[] { new ComponentFieldEdit("Damping", "0.5") }, target.Reply(null).Edits);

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
                (
                    ComponentEditorLevel.Engine,
                    "Engine",
                    [Entry("a", "EngineA"), Entry("b", "EngineB"), Entry("c", "EngineC")]
                ),
                (ComponentEditorLevel.Package, "PackageOne", [Entry("b", "PackageOneB"), Entry("c", "PackageOneC")]),
                (ComponentEditorLevel.Package, "PackageTwo", [Entry("c", "PackageTwoC")]),
                (ComponentEditorLevel.Project, "Project", [Entry("c", "ProjectC")]),
            },
            [],
            () => { }
        );
        Assert.Equal(
            new[]
            {
                new ComponentEditorDeclaration("a", "EngineA", "engine", false),
                new ComponentEditorDeclaration("b", "PackageOneB", "package", false),
                new ComponentEditorDeclaration("c", "ProjectC", "project", false),
            },
            registry.Declarations
        );

        var error = Assert.Throws<InvalidOperationException>(() =>
            ComponentEditorRegistry.Create(
                new (ComponentEditorLevel Level, string Assembly, IReadOnlyList<ComponentEditorEntry> Editors)[]
                {
                    (ComponentEditorLevel.Engine, "Engine", [Entry("b", "EngineB")]),
                    (ComponentEditorLevel.Package, "PackageOne", [Entry("b", "PackageOneB")]),
                    (ComponentEditorLevel.Package, "PackageTwo", [Entry("b", "PackageTwoB")]),
                },
                [],
                () => { }
            )
        );
        Assert.Equal(
            "'PackageOneB' (PackageOne) and 'PackageTwoB' (PackageTwo) both edit 'b' at the package level; "
                + "one ComponentEditor<T> per component type may be declared there.",
            error.Message
        );
    }

    [CustomComponentEditor("acacia.tests.UntypedCamera", SupportsMultiEdit = true)]
    internal sealed class UntypedCameraTestEditor : ComponentEditor
    {
        private static readonly PropertyPath Near = new("near");
        private static readonly PropertyPath Far = new("far");
        private static readonly PropertyPath Tint = new("tint");
        private static readonly PropertyPath OptionalTag = new("optional_tag");

        protected override void OnAdded(InspectorTarget target)
        {
            target.Set(Near, 0.5f);
            target.Set(OptionalTag, "main");
        }

        protected override ValidationResult Validate(InspectorTarget target, PropertyPath changed)
        {
            float near = target.Get<float>(Near);
            float far = target.Get<float>(Far);
            if (far <= near)
            {
                return ValidationResult.Refuse("Far clip must exceed Near clip.");
            }

            if (far > 500f)
            {
                return ValidationResult.Refuse("Far clip clamped to 500.", () => target.Set(Far, 500f));
            }

            return ValidationResult.Ok;
        }

        protected override void OnChanged(InspectorTarget target, PropertyPath changed)
        {
            if (changed == Far)
            {
                target.Set(Tint, new Color(0.25f, 0.5f, 0.75f, 1f));
            }
        }

        protected override Aabb3D? GetFrameBounds(InspectorTarget target) =>
            Aabb3D.FromCenterHalfExtents(Vector3.Zero, new Vector3(1f, 1f, target.Get<float>(Far) / 100f));
    }

    [Fact]
    public void InspectorTarget_UntypedReadsAndWritesByPropertyPathAndRunsDescriptorEditorHooks()
    {
        var values = new JsonObject
        {
            ["near"] = 0.1f,
            ["far"] = 100f,
            ["tint"] = new JsonArray(1f, 0.5f, 0.25f, 1f),
            ["target"] = "node-7",
            ["scores"] = new JsonArray(2, 4),
            ["settings"] = new JsonObject { ["Count"] = 3, ["Scale"] = 1.5f },
        };
        var target = new InspectorTarget(values, typeof(AuthoredValuesSettings).Assembly);

        Assert.Equal(0.1f, target.Get<float>(new PropertyPath("near")));
        Assert.Equal(new Color(1f, 0.5f, 0.25f, 1f), target.Get<Color>(new PropertyPath("tint")));
        Assert.Equal(
            new Acacia.Editor.World.NodeRef("node-7"),
            target.Get<Acacia.Editor.World.NodeRef>(new PropertyPath("target"))
        );
        Assert.Equal(4, target.Get<int>(new PropertyPath("scores[1]")));
        Assert.Equal(3, target.Get<int>(new PropertyPath("settings.Count")));
        Assert.Equal(
            new AuthoredValuesSettings { Count = 3, Scale = 1.5f },
            target.Get<AuthoredValuesSettings>(new PropertyPath("settings"))
        );

        target.Set(new PropertyPath("settings.Count"), 9);
        Assert.Equal(9, target.Get<int>(new PropertyPath("settings.Count")));
        target.Set(new PropertyPath("unset_optional"), 42);
        Assert.Equal(42, target.Get<int>(new PropertyPath("unset_optional")));
        Assert.Throws<ArgumentException>(() => target.Get<int>(new PropertyPath("")));
        Assert.Throws<ArgumentException>(() => target.Get<int>(new PropertyPath("[0]")));
        Assert.Throws<ArgumentException>(() => target.Get<int>(new PropertyPath("scores[-1]")));
        Assert.Throws<ArgumentException>(() => target.Get<int>(new PropertyPath("missing")));

        target.ReadOnly = true;
        Assert.Throws<InvalidOperationException>(() => target.Set(new PropertyPath("near"), 1f));

        var editor = new UntypedCameraTestEditor();
        var added = editor.Run(
            new ComponentEditorRequest(
                ComponentEditorRequest.AddedHook,
                ComponentTypes.Camera3DKey,
                null,
                new JsonObject { ["near"] = 0.1f, ["far"] = 100f }
            )
        );
        Assert.Equal(
            new[] { new ComponentFieldEdit("near", "0.5"), new ComponentFieldEdit("optional_tag", "main") },
            added.Edits
        );

        var refused = editor.Run(
            new ComponentEditorRequest(
                ComponentEditorRequest.ValidateHook,
                ComponentTypes.Camera3DKey,
                "far",
                new JsonObject { ["near"] = 5f, ["far"] = 2f }
            )
        );
        Assert.Equal(new ComponentEditorRefusal("Far clip must exceed Near clip.", Fixed: false), refused.Refusal);
        Assert.Empty(refused.Edits);

        var fixedUp = editor.Run(
            new ComponentEditorRequest(
                ComponentEditorRequest.ValidateHook,
                ComponentTypes.Camera3DKey,
                "far",
                new JsonObject { ["near"] = 0.5f, ["far"] = 900f }
            )
        );
        Assert.Equal(new ComponentEditorRefusal("Far clip clamped to 500.", Fixed: true), fixedUp.Refusal);
        Assert.Equal(new[] { new ComponentFieldEdit("far", "500") }, fixedUp.Edits);

        var changed = editor.Run(
            new ComponentEditorRequest(
                ComponentEditorRequest.ChangedHook,
                ComponentTypes.Camera3DKey,
                "far",
                new JsonObject { ["near"] = 0.5f, ["far"] = 500f }
            )
        );
        Assert.Equal(new[] { new ComponentFieldEdit("tint", "0.25,0.5,0.75,1") }, changed.Edits);

        var bounds = editor.Run(
            new ComponentEditorRequest(
                ComponentEditorRequest.FrameBoundsHook,
                ComponentTypes.Camera3DKey,
                null,
                new JsonObject { ["near"] = 0.5f, ["far"] = 250f }
            )
        );
        Assert.Equal(Aabb3D.FromCenterHalfExtents(Vector3.Zero, new Vector3(1f, 1f, 2.5f)), bounds.FrameBounds);
    }
}
