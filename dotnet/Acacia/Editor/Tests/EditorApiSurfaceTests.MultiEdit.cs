using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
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

    [Fact]
    public void ComponentEditor_ThatSupportsMultiEditSeesEveryNodeAndShowsAgainForAnotherSet()
    {
        var calls = new List<string>();
        AppDomain.CurrentDomain.SetData(MultiEditTestEditor.CallsKey, calls);
        try
        {
            using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
                new[] { typeof(MultiEditTestEditor).Assembly.Location });
            session.Invoke(() =>
            {
                var declaration = Assert.Single(
                    session.Declarations.ComponentEditors,
                    editor => editor.EditorType == typeof(MultiEditTestEditor).FullName);
                Assert.True(declaration.SupportsMultiEdit);
                Assert.False(Assert.Single(
                    session.Declarations.ComponentEditors,
                    other => other.EditorType == typeof(InspectorGuiLifecycleEditor).FullName).SupportsMultiEdit);
                Assert.True(Assert.Single(
                    session.Declarations.FieldDrawers,
                    drawer => drawer.DrawerType == typeof(MultiEditTestDrawer).FullName).SupportsMultiEdit);
                Assert.False(Assert.Single(
                    session.Declarations.FieldDrawers,
                    drawer => drawer.DrawerType == typeof(SliderTestDrawer).FullName).SupportsMultiEdit);

                ComponentEditorSection Section(params string[] nodes) =>
                    new("multi", nodes[0], nodes, declaration.ComponentType);

                session.ComponentEditors.Show(new[] { Section("a", "b") });
                session.ComponentEditors.Show(new[] { Section("a", "b") });
                Assert.Equal(new[] { "enable", "create a [a b]" }, calls);

                session.ComponentEditors.Show(new[] { Section("a", "c") });
                Assert.Equal(new[] { "enable", "create a [a b]", "disable", "enable", "create a [a c]" }, calls);
                session.ComponentEditors.Show(Array.Empty<ComponentEditorSection>());
                Assert.Equal("disable", calls[^1]);
            });
        }
        finally
        {
            AppDomain.CurrentDomain.SetData(MultiEditTestEditor.CallsKey, null);
        }
    }

    [Fact]
    public void ComponentEditorRegistry_RefusesASectionThatDoesNotListItsNodeFirst()
    {
        var registry = ComponentEditorRegistry.Create([], []);
        foreach (var nodes in new[] { new[] { "b", "a" }, Array.Empty<string>() })
        {
            var error = Assert.Throws<ArgumentException>(() => registry.Show(
                new[] { new ComponentEditorSection("section", "a", nodes, "component") }));
            Assert.Equal("Inspector section 'section' must list its node first.", error.Message);
        }
    }

    [Fact]
    public void FieldHandle_ReadsEveryNodeForMixedValuesAndWritesThemAllAtOnce()
    {
        var component = new ComponentTypeRef("script://GameAssembly/Game.Turret", "script://GameAssembly/Game.Turret");
        (bool Mixed, IReadOnlyList<string> Read, EditorHostRequest Write) Drawn(
            IReadOnlyDictionary<string, PropertyValue> values,
            params string[] nodes)
        {
            var host = new NodeValueHost(values);
            var field = new FieldHandle(
                nodes.Select(node => new NodeRef(node)).ToArray(),
                component,
                new PropertyPath("Range"),
                "Range",
                null);
            Assert.Equal(new NodeRef(nodes[0]), field.Node);
            Assert.Equal(nodes.Select(node => new NodeRef(node)), field.Nodes);
            bool mixed;
            using (EditorApi.InstallBridge(new EditorHostBridge(host)))
            {
                mixed = field.HasMultipleValues();
                field.SetValue(PropertyValue.Float(45));
            }

            var read = host.Calls
                .Where(call => call.Api == "Acacia.Editor.Inspection.Inspector.GetValue")
                .Select(call => ((NodeRef)call.Arguments["node"]!).Value)
                .ToArray();
            var write = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Inspection.Inspector.SetValue");
            return (mixed, read, write);
        }

        var differing = Drawn(
            new Dictionary<string, PropertyValue> { ["a"] = PropertyValue.Float(1), ["b"] = PropertyValue.Float(2) },
            "a",
            "b");
        Assert.True(differing.Mixed);
        Assert.Equal(new[] { "a", "b" }, differing.Read);
        Assert.Equal(
            new[] { new NodeRef("a"), new NodeRef("b") },
            Assert.IsAssignableFrom<IEnumerable<NodeRef>>(differing.Write.Arguments["nodes"]));
        Assert.False(differing.Write.Arguments.ContainsKey("node"));
        Assert.Equal(component, differing.Write.Arguments["componentType"]);
        Assert.Equal(new PropertyPath("Range"), differing.Write.Arguments["path"]);
        Assert.Equal(PropertyValue.Float(45), differing.Write.Arguments["value"]);

        // Arrays and tables are compared by their items and fields.
        static PropertyValue Waypoints(float last) => PropertyValue.Array(
        [
            PropertyValue.Table(new Dictionary<string, PropertyValue> { ["speed"] = PropertyValue.Float(1) }),
            PropertyValue.Float(last),
        ]);
        var same = Drawn(
            new Dictionary<string, PropertyValue> { ["a"] = Waypoints(3), ["b"] = Waypoints(3), ["c"] = Waypoints(3) },
            "a",
            "b",
            "c");
        Assert.False(same.Mixed);
        Assert.Equal(new[] { "a", "b", "c" }, same.Read);
        Assert.True(Drawn(
            new Dictionary<string, PropertyValue> { ["a"] = Waypoints(3), ["b"] = Waypoints(3), ["c"] = Waypoints(4) },
            "a",
            "b",
            "c").Mixed);

        var one = Drawn(new Dictionary<string, PropertyValue> { ["a"] = PropertyValue.Float(1) }, "a");
        Assert.False(one.Mixed);
        Assert.Empty(one.Read);
        Assert.Equal(
            new[] { new NodeRef("a") },
            Assert.IsAssignableFrom<IEnumerable<NodeRef>>(one.Write.Arguments["nodes"]));
    }

    /// <summary>A host that answers GetValue with the value of the node it names.</summary>
    private sealed class NodeValueHost(IReadOnlyDictionary<string, PropertyValue> values) : IEditorHost
    {
        public List<EditorHostRequest> Calls { get; } = new();

        public EditorHostResponse Dispatch(EditorHostRequest request)
        {
            Calls.Add(request);
            return request.Api == "Acacia.Editor.Inspection.Inspector.GetValue"
                ? EditorHostResponse.Success(values[((NodeRef)request.Arguments["node"]!).Value])
                : EditorHostResponse.Success();
        }
    }
}

/// <summary>The script the multi-edit fixture edits; abstract, so nothing registers it.</summary>
public abstract class MultiEditTestScript : AcaciaScript
{
}

/// <summary>The attribute the multi-edit drawer fixture draws.</summary>
public sealed class MultiEditTestAttribute : InspectorAttribute
{
}

/// <summary>
/// Edits several selected nodes at once and records its lifecycle in
/// AppDomain data, which the session's own copy of this assembly shares with
/// the tests.
/// </summary>
public sealed class MultiEditTestEditor : ComponentEditor<MultiEditTestScript>
{
    public const string CallsKey = "acacia.tests.component-editor-multi-edit";

    protected override bool SupportsMultiEdit => true;

    protected override void OnEnable() => Record("enable");

    protected override void CreateInspectorGUI(InspectorGui gui) =>
        Record($"create {gui.Node.Value} [{string.Join(' ', gui.Nodes.Select(node => node.Value))}]");

    protected override void OnDisable() => Record("disable");

    private static void Record(string call) =>
        (AppDomain.CurrentDomain.GetData(CallsKey) as List<string>)?.Add(call);
}

[CustomFieldDrawer(typeof(MultiEditTestAttribute))]
public sealed class MultiEditTestDrawer : FieldDrawer
{
    public override bool SupportsMultiEdit => true;
}
