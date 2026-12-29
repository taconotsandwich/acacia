using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Tests;

// A window over the kinds of state a reload keeps: a nested struct, a list, a dictionary
// whose initializer picks its comparer, an enum, a private [SerializeField] field and two
// [Reference] fields sharing one object.
public sealed class StateWindow : EditorWindow
{
    public const string Id = "acacia.tests.tree-state.window";

    public StateWindowLayout Layout = new() { Columns = 2, Label = "grid" };
    public List<string> Recent = new() { "default" };
    public Dictionary<string, int> Widths = new(StringComparer.OrdinalIgnoreCase);
    public StateWindowMode Mode = StateWindowMode.Edit;

    [SerializeField]
    private string note = "default";

    [Reference]
    public IStateWindowShape? First;

    [Reference]
    public IStateWindowShape? Second;

    [NonSerialized]
    public int Transient;

    public void Fill()
    {
        Layout = new StateWindowLayout { Columns = 3, Label = "wide" };
        Recent = new List<string> { "b", "a" };
        Widths["Name"] = 120;
        Mode = StateWindowMode.Play;
        note = "kept";
        var shared = new StateWindowCircle { Radius = 2.5f };
        First = shared;
        Second = shared;
        Transient = 9;
    }

    public void ConfigureProperties()
    {
        Title = "Custom Runtime Title";
        MinSize = new System.Numerics.Vector2(420.0f, 260.0f);
        MaxSize = new System.Numerics.Vector2(640.0f, float.PositiveInfinity);
        HasUnsavedChanges = true;
        UpdateInterval = TimeSpan.FromMilliseconds(25);
    }

    public string DescribeProperties() =>
        string.Join(
            "|",
            Title,
            MinSize.X.ToString(System.Globalization.CultureInfo.InvariantCulture),
            MinSize.Y.ToString(System.Globalization.CultureInfo.InvariantCulture),
            float.IsFinite(MaxSize.X) ? MaxSize.X.ToString(System.Globalization.CultureInfo.InvariantCulture) : "inf",
            float.IsFinite(MaxSize.Y) ? MaxSize.Y.ToString(System.Globalization.CultureInfo.InvariantCulture) : "inf",
            HasUnsavedChanges,
            UpdateInterval.TotalMilliseconds.ToString(System.Globalization.CultureInfo.InvariantCulture)
        );

    public string Describe() =>
        string.Join(
            "|",
            Layout.Label + ":" + Layout.Columns,
            string.Join(",", Recent),
            ReferenceEquals(Widths.Comparer, StringComparer.OrdinalIgnoreCase) ? "ignore-case" : "other",
            string.Join(",", Widths.Select(pair => pair.Key + "=" + pair.Value)),
            Mode,
            note,
            First is StateWindowCircle circle && ReferenceEquals(First, Second)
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

public sealed class ConstructorPropsWindow : EditorWindow
{
    public const string Id = "acacia.tests.constructor-props.window";
    public const string ConfigEnv = "ACACIA_TEST_CTOR_PROPS_FILE";

    public ConstructorPropsWindow()
    {
        string? configFile = Environment.GetEnvironmentVariable(ConfigEnv);
        if (string.IsNullOrEmpty(configFile) || !File.Exists(configFile))
        {
            Title = "V1 Title";
            MinSize = new System.Numerics.Vector2(300.0f, 200.0f);
            return;
        }

        string[] parts = File.ReadAllText(configFile).Split('|');
        Title = parts[0];
        MinSize = new System.Numerics.Vector2(
            float.Parse(parts[1], System.Globalization.CultureInfo.InvariantCulture),
            float.Parse(parts[2], System.Globalization.CultureInfo.InvariantCulture)
        );
    }

    public void SetRuntimeTitle(string title) => Title = title;

    public string DescribeProperties() =>
        string.Join(
            "|",
            Title,
            MinSize.X.ToString(System.Globalization.CultureInfo.InvariantCulture),
            MinSize.Y.ToString(System.Globalization.CultureInfo.InvariantCulture)
        );

    [OnCodeInitializing]
    private static void Register() =>
        EditorWindowRegistry.Register(
            new EditorWindowDescriptor(Id, "Constructor props", "Tests", DockArea.Right),
            () => new ConstructorPropsWindow()
        );
}
