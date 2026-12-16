using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Tests;

// A window over the kinds of state a reload keeps: a nested struct, a list, a dictionary
// whose initializer picks its comparer, an enum, a private [SerializeField] field and two
// [Reference] fields sharing one object.
public sealed class StateWindow : EditorWindow
{
    public const string Id = "acacia.tests.tree-state.window";

    public EditorWindowTreeStateTests.Layout Layout = new() { Columns = 2, Label = "grid" };
    public List<string> Recent = new() { "default" };
    public Dictionary<string, int> Widths = new(StringComparer.OrdinalIgnoreCase);
    public EditorWindowTreeStateTests.Mode Mode = EditorWindowTreeStateTests.Mode.Edit;

    [SerializeField]
    private string note = "default";

    [Reference]
    public EditorWindowTreeStateTests.IShape? First;

    [Reference]
    public EditorWindowTreeStateTests.IShape? Second;

    [NonSerialized]
    public int Transient;

    public void Fill()
    {
        Layout = new EditorWindowTreeStateTests.Layout { Columns = 3, Label = "wide" };
        Recent = new List<string> { "b", "a" };
        Widths["Name"] = 120;
        Mode = EditorWindowTreeStateTests.Mode.Play;
        note = "kept";
        var shared = new EditorWindowTreeStateTests.Circle { Radius = 2.5f };
        First = shared;
        Second = shared;
        Transient = 9;
    }

    public string Describe() =>
        string.Join(
            "|",
            Layout.Label + ":" + Layout.Columns,
            string.Join(",", Recent),
            ReferenceEquals(Widths.Comparer, StringComparer.OrdinalIgnoreCase) ? "ignore-case" : "other",
            string.Join(",", Widths.Select(pair => pair.Key + "=" + pair.Value)),
            Mode,
            note,
            First is EditorWindowTreeStateTests.Circle circle && ReferenceEquals(First, Second)
                    ? "shared:" + circle.Radius.ToString(System.Globalization.CultureInfo.InvariantCulture)
                : First is null ? "none"
                : "apart",
            "transient=" + Transient
        );

    [OnCodeInitializing]
    private static void Register() =>
        EditorWindowRegistry.Register(new EditorWindowDescriptor(Id, "Tree state", "Tests", DockArea.Right), () =>
            new StateWindow()
        );
}
