using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void ComponentEditor_ThatSupportsMultiEditSeesEveryNodeAndShowsAgainForAnotherSet()
    {
        var calls = new List<string>();
        AppDomain.CurrentDomain.SetData(MultiEditTestEditor.CallsKey, calls);
        try
        {
            using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
                new[] { typeof(MultiEditTestEditor).Assembly.Location }
            );
            session.Invoke(() =>
            {
                var declaration = Assert.Single(session.Declarations.ComponentEditors, editor =>
                    editor.EditorType == typeof(MultiEditTestEditor).FullName
                );
                Assert.True(declaration.SupportsMultiEdit);
                Assert.False(
                    Assert
                        .Single(session.Declarations.ComponentEditors, other =>
                            other.EditorType == typeof(InspectorGuiLifecycleEditor).FullName
                        )
                        .SupportsMultiEdit
                );
                Assert.True(
                    Assert
                        .Single(session.Declarations.FieldDrawers, drawer =>
                            drawer.DrawerType == typeof(MultiEditTestDrawer).FullName
                        )
                        .SupportsMultiEdit
                );
                Assert.False(
                    Assert
                        .Single(session.Declarations.FieldDrawers, drawer =>
                            drawer.DrawerType == typeof(SliderTestDrawer).FullName
                        )
                        .SupportsMultiEdit
                );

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
    public void ComponentEditorRegistry_ReadsDeclarationsWithoutConstructingEditorsOrDrawers()
    {
        int created = 0;
        var registry = ComponentEditorRegistry.Create(
            new[]
            {
                (
                    ComponentEditorLevel.Project,
                    "Tests",
                    (IReadOnlyList<ComponentEditorEntry>)
                        [
                            new ComponentEditorEntry(
                                "script://Tests/Comp",
                                "Tests.CompEditor",
                                () =>
                                {
                                    created++;
                                    throw new InvalidOperationException("must not construct editor");
                                },
                                SupportsMultiEdit: true
                            ),
                        ]
                ),
            },
            new[]
            {
                (
                    ComponentEditorLevel.Project,
                    "Tests",
                    (IReadOnlyList<FieldDrawerEntry>)
                        [
                            new FieldDrawerEntry(
                                "script://Tests/Attr",
                                "Tests.AttrDrawer",
                                () =>
                                {
                                    created++;
                                    throw new InvalidOperationException("must not construct drawer");
                                },
                                SupportsMultiEdit: true
                            ),
                        ]
                ),
            },
            () => { }
        );

        Assert.True(Assert.Single(registry.Declarations).SupportsMultiEdit);
        Assert.True(Assert.Single(registry.FieldDrawerDeclarations).SupportsMultiEdit);
        Assert.Equal(0, created);
    }

    [Fact]
    public void ComponentEditorRegistry_RefusesASectionThatDoesNotListItsNodeFirst()
    {
        var registry = ComponentEditorRegistry.Create([], [], () => { });
        foreach (var nodes in new[] { new[] { "b", "a" }, Array.Empty<string>() })
        {
            var error = Assert.Throws<ArgumentException>(() =>
                registry.Show(new[] { new ComponentEditorSection("section", "a", nodes, "component") })
            );
            Assert.Equal("Inspector section 'section' must list its node first.", error.Message);
        }
    }

    [Fact]
    public void FieldHandle_ReadsEveryNodeForMixedValuesAndWritesThemAllAtOnce()
    {
        var component = new ComponentTypeRef("script://GameAssembly/Game.Turret", "script://GameAssembly/Game.Turret");
        (bool Mixed, IReadOnlyList<string> Read, EditorHostRequest Write) Drawn(
            IReadOnlyDictionary<string, PropertyValue> values,
            params string[] nodes
        )
        {
            var host = new NodeValueHost(values);
            var field = new FieldHandle(
                nodes.Select(node => new NodeRef(node)).ToArray(),
                component,
                new PropertyPath("Range"),
                "Range",
                null
            );
            Assert.Equal(new NodeRef(nodes[0]), field.Node);
            Assert.Equal(nodes.Select(node => new NodeRef(node)), field.Nodes);
            bool mixed;
            using (EditorApi.InstallBridge(new EditorHostBridge(host)))
            {
                mixed = field.HasMultipleValues();
                field.SetValue(PropertyValue.Float(45));
            }

            var read = host
                .Calls.Where(call => call.Api == "Acacia.Editor.Session.Inspector.GetValues")
                .SelectMany(call => (IEnumerable<NodeRef>)call.Arguments["nodes"]!)
                .Select(node => node.Value)
                .ToArray();
            var write = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Session.Inspector.SetValue");
            return (mixed, read, write);
        }

        var differing = Drawn(
            new Dictionary<string, PropertyValue> { ["a"] = PropertyValue.Float(1), ["b"] = PropertyValue.Float(2) },
            "a",
            "b"
        );
        Assert.True(differing.Mixed);
        Assert.Equal(new[] { "a", "b" }, differing.Read);
        Assert.Equal(
            new[] { new NodeRef("a"), new NodeRef("b") },
            Assert.IsAssignableFrom<IEnumerable<NodeRef>>(differing.Write.Arguments["nodes"])
        );
        Assert.False(differing.Write.Arguments.ContainsKey("node"));
        Assert.Equal(component, differing.Write.Arguments["componentType"]);
        Assert.Equal(new PropertyPath("Range"), differing.Write.Arguments["path"]);
        Assert.Equal(PropertyValue.Float(45), differing.Write.Arguments["value"]);

        // Arrays and tables are compared by their items and fields.
        static PropertyValue Waypoints(float last) =>
            PropertyValue.Array([
                PropertyValue.Table(new Dictionary<string, PropertyValue> { ["speed"] = PropertyValue.Float(1) }),
                PropertyValue.Float(last),
            ]);
        var same = Drawn(
            new Dictionary<string, PropertyValue>
            {
                ["a"] = Waypoints(3),
                ["b"] = Waypoints(3),
                ["c"] = Waypoints(3),
            },
            "a",
            "b",
            "c"
        );
        Assert.False(same.Mixed);
        Assert.Equal(new[] { "a", "b", "c" }, same.Read);
        Assert.True(
            Drawn(
                new Dictionary<string, PropertyValue>
                {
                    ["a"] = Waypoints(3),
                    ["b"] = Waypoints(3),
                    ["c"] = Waypoints(4),
                },
                "a",
                "b",
                "c"
            ).Mixed
        );

        var one = Drawn(new Dictionary<string, PropertyValue> { ["a"] = PropertyValue.Float(1) }, "a");
        Assert.False(one.Mixed);
        Assert.Empty(one.Read);
        Assert.Equal(
            new[] { new NodeRef("a") },
            Assert.IsAssignableFrom<IEnumerable<NodeRef>>(one.Write.Arguments["nodes"])
        );
    }

    /// <summary>A host that answers GetValues with the values of the nodes it names.</summary>
    private sealed class NodeValueHost(IReadOnlyDictionary<string, PropertyValue> values) : IEditorHost
    {
        public List<EditorHostRequest> Calls { get; } = new();

        public EditorHostResponse Dispatch(EditorHostRequest request)
        {
            Calls.Add(request);
            if (request.Api == "Acacia.Editor.Session.Inspector.GetValues")
            {
                var nodes = ((IEnumerable<NodeRef>)request.Arguments["nodes"]!).Select(node => node.Value).ToArray();
                var first = values[nodes[0]];
                bool mixed = nodes.Skip(1).Any(node => !Same(first, values[node]));
                return EditorHostResponse.Success(new PropertyBatch(1, [new PropertyRead(first, mixed)]));
            }

            return EditorHostResponse.Success();
        }

        private static bool Same(PropertyValue a, PropertyValue b)
        {
            if (a.Items is not null || b.Items is not null)
            {
                return a with { Items = null } == b with { Items = null }
                    && a.Items is not null
                    && b.Items is not null
                    && a.Items.Count == b.Items.Count
                    && a.Items.Zip(b.Items).All(pair => Same(pair.First, pair.Second));
            }

            if (a.Fields is not null || b.Fields is not null)
            {
                return a with { Fields = null } == b with { Fields = null }
                    && a.Fields is not null
                    && b.Fields is not null
                    && a.Fields.Count == b.Fields.Count
                    && a.Fields.All(pair => b.Fields.TryGetValue(pair.Key, out var other) && Same(pair.Value, other));
            }

            return a == b;
        }
    }
}
