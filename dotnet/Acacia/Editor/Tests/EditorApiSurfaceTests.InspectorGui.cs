using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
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
    public void InspectorGui_AddsTheDefaultFieldsOnceWhereCalled()
    {
        var before = new InspectorGui([new NodeRef("node")]);
        before.AddDefaultFields();
        before.Load("Editor/Turret.html");
        Assert.Equal(InspectorDefaultFields.BeforeDocument, before.DefaultFields);
        Assert.Throws<InvalidOperationException>(before.AddDefaultFields);

        var after = new InspectorGui([new NodeRef("node")]);
        after.Load("Editor/Turret.html");
        after.AddDefaultFields();
        Assert.Equal(InspectorDefaultFields.AfterDocument, after.DefaultFields);

        var without = new InspectorGui([new NodeRef("node")]);
        without.Load("Editor/Turret.html");
        Assert.Null(without.DefaultFields);
    }

    [Fact]
    public void ComponentEditor_EnablesWhileItsSectionShowsAndDisablesBeforeTheCodeUnloads()
    {
        var calls = new List<string>();
        AppDomain.CurrentDomain.SetData(InspectorGuiLifecycleEditor.CallsKey, calls);
        var paths = new[] { typeof(InspectorGuiLifecycleEditor).Assembly.Location };
        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(paths);
        EditorPluginBootstrap.EditorPluginStartupSession? next = null;
        try
        {
            static ComponentEditorSection Section(EditorPluginBootstrap.EditorPluginStartupSession session, string node) =>
                new($"lifecycle:{node}", node, [node], Assert.Single(
                    session.Declarations.ComponentEditors,
                    declaration => declaration.EditorType == typeof(InspectorGuiLifecycleEditor).FullName).ComponentType);

            first.Invoke(() =>
            {
                var a = Section(first, "a");
                first.ComponentEditors.Show(new[] { a });
                first.ComponentEditors.Show(new[] { a });
                Assert.Equal(new[] { "enable", "create a" }, calls);

                // The Inspector moves to another node that carries the component.
                first.ComponentEditors.Show(new[] { Section(first, "b") });
                Assert.Equal(new[] { "enable", "create a", "disable", "enable", "create b" }, calls);

                // It moves to several nodes, which show no section of an
                // editor that does not support multi-edit.
                first.ComponentEditors.Show(Array.Empty<ComponentEditorSection>());
                Assert.Equal("disable", calls[^1]);

                // A GUI that fails to build runs OnDisable as cleanup and
                // shows the default rows; hiding it runs OnDisable no more.
                calls.Clear();
                var broken = Assert.Single(first.ComponentEditors.Show(new[] { Section(first, "broken") }));
                Assert.Equal(ComponentEditorGuiLayout.BeforeDocument, broken.DefaultFields);
                first.ComponentEditors.Show(Array.Empty<ComponentEditorSection>());
                Assert.Equal(new[] { "enable", "create broken", "disable" }, calls);

                first.ComponentEditors.Show(new[] { a });
            });

            // The reload disables the shown section before the old code
            // unloads; the new code enables it when the Inspector shows it.
            calls.Clear();
            next = EditorPluginBootstrap.ReloadForTesting(first, paths);
            Assert.Equal(new[] { "disable" }, calls);
            next.Invoke(() => next.ComponentEditors.Show(new[] { Section(next, "a") }));
            Assert.Equal(new[] { "disable", "enable", "create a" }, calls);
        }
        finally
        {
            next?.Dispose();
            first.Dispose();
            AppDomain.CurrentDomain.SetData(InspectorGuiLifecycleEditor.CallsKey, null);
        }

        Assert.Equal(new[] { "disable", "enable", "create a", "disable" }, calls);
    }
}

/// <summary>The script the inspector GUI fixtures edit; abstract, so nothing registers it.</summary>
public abstract class InspectorGuiTurret : AcaciaScript
{
    public float Range;
}

/// <summary>The script whose editor's GUI fails to build; abstract, so nothing registers it.</summary>
public abstract class InspectorGuiBroken : AcaciaScript
{
}

public sealed class InspectorGuiTurretEditor : ComponentEditor<InspectorGuiTurret>
{
    private int built;

    protected override void CreateInspectorGUI(InspectorGui gui)
    {
        built++;
        gui.Load("Editor/Turret.html");
        gui.AddDefaultFields();
    }

    protected override void OnAdded(InspectorTarget<InspectorGuiTurret> target) =>
        target.Set(s => s.Range, built);
}

public sealed class InspectorGuiBrokenEditor : ComponentEditor<InspectorGuiBroken>
{
    protected override void CreateInspectorGUI(InspectorGui gui)
    {
        gui.Load("Editor/Broken.html");
        throw new InvalidOperationException("The broken fixture fails to build its GUI.");
    }
}

/// <summary>The script the lifecycle fixture edits; abstract, so nothing registers it.</summary>
public abstract class InspectorGuiLifecycle : AcaciaScript
{
}

/// <summary>
/// Records its lifecycle in AppDomain data, which the session's own copy of
/// this assembly shares with the tests. Its GUI fails to build on the node
/// named <c>broken</c>.
/// </summary>
public sealed class InspectorGuiLifecycleEditor : ComponentEditor<InspectorGuiLifecycle>
{
    public const string CallsKey = "acacia.tests.component-editor-lifecycle";

    protected override void OnEnable() => Record("enable");

    protected override void CreateInspectorGUI(InspectorGui gui)
    {
        Record($"create {gui.Node.Value}");
        if (gui.Node.Value == "broken")
        {
            throw new InvalidOperationException("The lifecycle fixture fails to build its GUI here.");
        }

        gui.AddDefaultFields();
    }

    protected override void OnDisable() => Record("disable");

    private static void Record(string call) =>
        (AppDomain.CurrentDomain.GetData(CallsKey) as List<string>)?.Add(call);
}
