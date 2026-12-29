using Acacia.Editor.Inspection;

namespace Acacia.Editor.Tests;

/// <summary>
/// Edits several selected nodes at once and records its lifecycle in
/// AppDomain data, which the session's own copy of this assembly shares with
/// the tests.
/// </summary>
[CustomComponentEditor(typeof(MultiEditTestScript), SupportsMultiEdit = true)]
public sealed class MultiEditTestEditor : ComponentEditor<MultiEditTestScript>
{
    public const string CallsKey = "acacia.tests.component-editor-multi-edit";

    protected override void OnEnable() => Record("enable");

    protected override void CreateInspectorGui(InspectorGui gui) =>
        Record($"create {gui.Node.Value} [{string.Join(' ', gui.Nodes.Select(node => node.Value))}]");

    protected override void OnDisable() => Record("disable");

    private static void Record(string call) => (AppDomain.CurrentDomain.GetData(CallsKey) as List<string>)?.Add(call);
}
