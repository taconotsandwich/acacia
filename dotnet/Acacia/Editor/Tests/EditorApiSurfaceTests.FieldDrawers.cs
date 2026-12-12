using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void FieldDrawer_BuildsItsGuiForEachFieldItDraws()
    {
        var calls = new List<string>();
        AppDomain.CurrentDomain.SetData(SliderTestDrawer.CallsKey, calls);
        try
        {
            using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
                new[] { typeof(SliderTestDrawer).Assembly.Location });
            session.Invoke(() =>
            {
                string Drawn(Type drawer) => Assert.Single(
                    session.Declarations.FieldDrawers,
                    declaration => declaration.DrawerType == drawer.FullName).Attribute;
                const string turret = "script://GameAssembly/Game.Turret";
                static ComponentEditorSection Section(string path, string attribute, JsonObject? arguments) =>
                    new(
                        $"field-drawer:node|{turret}|{path}",
                        "node",
                        ["node"],
                        turret,
                        new DrawnField(path, $"{path} label", attribute, arguments));

                var slider = Drawn(typeof(SliderTestDrawer));
                Assert.Equal("script://GameAssembly/Acacia.Editor.Tests.SliderTestAttribute", slider);
                var range = Section("Range", slider, new JsonObject { ["max"] = 90f });
                var reach = Section("Reach", slider, new JsonObject { ["max"] = 5f, ["Step"] = 1f });
                var broken = Section("Broken", Drawn(typeof(BrokenTestDrawer)), null);

                var shown = session.ComponentEditors.Show(new[] { range, reach, broken });
                Assert.Equal(
                    new (string, string?, string?)[]
                    {
                        (range.Id, "Editor/Slider.html", null),
                        (reach.Id, "Editor/Slider.html", null),
                        (broken.Id, null, null),
                    },
                    shown.Select(layout => (layout.Id, layout.Document, layout.DefaultFields)));
                Assert.Equal(
                    new[]
                    {
                        $"node {turret} Range 'Range label' max 90 no step, build 1",
                        $"node {turret} Reach 'Reach label' max 5 step 1, build 1",
                    },
                    calls);

                // Listed again as it was, each field keeps its GUI.
                Assert.Equal(shown, session.ComponentEditors.Show(new[] { range, reach, broken }));
                Assert.Equal(2, calls.Count);

                // The attribute's arguments changed: that field gets a new drawer and GUI.
                var narrowed = Section("Range", slider, new JsonObject { ["max"] = 45f });
                var reshown = session.ComponentEditors.Show(new[] { narrowed, reach, broken });
                Assert.NotEqual(shown[0].Instance, reshown[0].Instance);
                Assert.Equal(shown.Skip(1), reshown.Skip(1));
                Assert.Equal($"node {turret} Range 'Range label' max 45 no step, build 1", Assert.Single(calls.Skip(2)));
            });
        }
        finally
        {
            AppDomain.CurrentDomain.SetData(SliderTestDrawer.CallsKey, null);
        }
    }

    [Fact]
    public void FieldHandle_ReadsAndWritesItsFieldThroughTheInspector()
    {
        var host = new RecordingHost();
        host.ReturnValues["Acacia.Editor.Inspection.Inspector.GetValue"] = PropertyValue.Float(30);
        var component = new ComponentTypeRef("script://GameAssembly/Game.Turret", "script://GameAssembly/Game.Turret");
        var field = new FieldHandle(
            [new NodeRef("node")],
            component,
            new PropertyPath("Range"),
            "Range",
            new JsonObject { ["max"] = 90f, ["Label"] = "Reach" });

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            Assert.Equal(PropertyValue.Float(30), field.GetValue());
            field.SetValue(PropertyValue.Float(45));
        }

        var get = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Inspection.Inspector.GetValue");
        Assert.Equal(new NodeRef("node"), get.Arguments["node"]);
        Assert.Equal(component, get.Arguments["componentType"]);
        Assert.Equal(new PropertyPath("Range"), get.Arguments["path"]);
        var set = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Inspection.Inspector.SetValue");
        Assert.Equal(
            new[] { new NodeRef("node") },
            Assert.IsAssignableFrom<IEnumerable<NodeRef>>(set.Arguments["nodes"]));
        Assert.Equal(new PropertyPath("Range"), set.Arguments["path"]);
        Assert.Equal(PropertyValue.Float(45), set.Arguments["value"]);

        Assert.True(field.HasArgument("max"));
        Assert.Equal(90f, field.Argument<float>("max"));
        Assert.Equal("Reach", field.Argument<string>("Label"));
        Assert.False(field.HasArgument("min"));
        Assert.Throws<KeyNotFoundException>(() => field.Argument<float>("min"));
        var bare = new FieldHandle([new NodeRef("node")], component, new PropertyPath("Range"), "Range", null);
        Assert.False(bare.HasArgument("max"));
        Assert.Throws<KeyNotFoundException>(() => bare.Argument<float>("max"));
    }

    [Fact]
    public void ComponentEditorRegistry_PrefersAProjectFieldDrawerOverAPackageOrEngineOne()
    {
        static FieldDrawerEntry Entry(string attribute, string drawerType) =>
            new(attribute, drawerType, () => new SliderTestDrawer());

        var registry = ComponentEditorRegistry.Create(
            [],
            new (ComponentEditorLevel Level, string Assembly, IReadOnlyList<FieldDrawerEntry> Drawers)[]
            {
                (ComponentEditorLevel.Engine, "Engine", [Entry("a", "EngineA"), Entry("b", "EngineB")]),
                (ComponentEditorLevel.Package, "Package", [Entry("b", "PackageB")]),
                (ComponentEditorLevel.Project, "Project", [Entry("b", "ProjectB")]),
            });
        Assert.Equal(
            new[]
            {
                new FieldDrawerDeclaration("a", "EngineA", "engine", false),
                new FieldDrawerDeclaration("b", "ProjectB", "project", false),
            },
            registry.FieldDrawerDeclarations);
        Assert.Empty(registry.Declarations);

        var error = Assert.Throws<InvalidOperationException>(() => ComponentEditorRegistry.Create(
            [],
            new (ComponentEditorLevel Level, string Assembly, IReadOnlyList<FieldDrawerEntry> Drawers)[]
            {
                (ComponentEditorLevel.Package, "PackageOne", [Entry("b", "PackageOneB")]),
                (ComponentEditorLevel.Package, "PackageTwo", [Entry("b", "PackageTwoB")]),
            }));
        Assert.Equal(
            "'PackageOneB' (PackageOne) and 'PackageTwoB' (PackageTwo) both draw 'b' at the package level; " +
            "one FieldDrawer per attribute type may be declared there.",
            error.Message);
    }
}

/// <summary>The attribute the slider fixture draws.</summary>
public sealed class SliderTestAttribute(float max) : InspectorAttribute
{
    public float Max { get; } = max;

    public float Step { get; set; }
}

/// <summary>The attribute the broken fixture draws.</summary>
public sealed class BrokenTestAttribute : InspectorAttribute
{
}

/// <summary>
/// Records each field it draws in AppDomain data, which the session's own
/// copy of this assembly shares with the tests, with how many GUIs this
/// drawer built.
/// </summary>
[CustomFieldDrawer(typeof(SliderTestAttribute))]
public sealed class SliderTestDrawer : FieldDrawer
{
    public const string CallsKey = "acacia.tests.field-drawer";

    private int built;

    public override void CreateFieldGUI(EditorGui gui, FieldHandle field)
    {
        built++;
        var step = field.HasArgument("Step") ? $"step {field.Argument<float>("Step")}" : "no step";
        (AppDomain.CurrentDomain.GetData(CallsKey) as List<string>)?.Add(
            $"{field.Node.Value} {field.Component.StableId} {field.Path.Value} '{field.DisplayName}' " +
            $"max {field.Argument<float>("max")} {step}, build {built}");
        gui.Load("Editor/Slider.html");
    }
}

[CustomFieldDrawer(typeof(BrokenTestAttribute))]
public sealed class BrokenTestDrawer : FieldDrawer
{
    public override void CreateFieldGUI(EditorGui gui, FieldHandle field)
    {
        gui.Load("Editor/Broken.html");
        throw new InvalidOperationException("The broken drawer fails to build its GUI.");
    }
}
