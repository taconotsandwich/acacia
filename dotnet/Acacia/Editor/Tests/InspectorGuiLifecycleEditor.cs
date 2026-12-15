using Acacia.Editor.Inspection;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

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
