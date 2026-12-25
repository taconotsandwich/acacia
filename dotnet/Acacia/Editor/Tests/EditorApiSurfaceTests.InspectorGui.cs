using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void InspectorGui_AddsTheDefaultFieldsOnceWhereCalled()
    {
        var before = new InspectorGui([new NodeRef("node")], () => { });
        before.AddDefaultFields();
        before.Load("Editor/Turret.html");
        Assert.Equal(InspectorDefaultFields.BeforeDocument, before.DefaultFields);
        Assert.Throws<InvalidOperationException>(before.AddDefaultFields);

        var after = new InspectorGui([new NodeRef("node")], () => { });
        after.Load("Editor/Turret.html");
        after.AddDefaultFields();
        Assert.Equal(InspectorDefaultFields.AfterDocument, after.DefaultFields);

        var without = new InspectorGui([new NodeRef("node")], () => { });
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
            static ComponentEditorSection Section(
                EditorPluginBootstrap.EditorPluginStartupSession session,
                string node
            ) =>
                new(
                    $"lifecycle:{node}",
                    node,
                    [node],
                    Assert
                        .Single(session.Declarations.ComponentEditors, declaration =>
                            declaration.EditorType == typeof(InspectorGuiLifecycleEditor).FullName
                        )
                        .ComponentType
                );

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
