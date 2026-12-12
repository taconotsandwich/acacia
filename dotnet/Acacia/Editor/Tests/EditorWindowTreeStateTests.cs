using System.Reflection;
using System.Text;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>
/// Window state goes through the store as a value tree: the next session restores it into a
/// fresh window, and a value that no longer fits drops that window's state with one warning.
/// </summary>
public sealed class EditorWindowTreeStateTests
{
    private const string Filled = "wide:3|b,a|ignore-case|Name=120|Play|kept|shared:2.5|transient=0";
    private const string Defaults = "grid:2|default|ignore-case||Edit|default|none|transient=0";

    [Fact]
    public void Window_state_survives_the_store_and_a_bad_value_drops_it_with_one_warning()
    {
        string directory = Path.Combine(Path.GetTempPath(), "acacia-window-tree-state-" + Guid.NewGuid().ToString("N"));
        var location = new EditorWindowStateLocation("project", Path.Combine(directory, "window-state.bin"));
        var paths = new[] { typeof(StateWindow).Assembly.Location };
        try
        {
            using (var first = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location))
            {
                first.Invoke(() => first.Windows.OpenById(StateWindow.Id));
                Call(first.Windows.OpenWindow(StateWindow.Id)!, nameof(StateWindow.Fill));
            }

            using (var second = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location))
                Assert.Equal(Filled, Call(second.Windows.OpenWindow(StateWindow.Id)!, nameof(StateWindow.Describe)));

            // The Columns integer becomes a float: the same 8 bytes, the wrong value type.
            var store = new EditorWindowStateStore(location);
            var states = store.Read().ToArray();
            int index = Array.FindIndex(states, state => state.Id == StateWindow.Id);
            states[index] = states[index] with { Payload = Retag(states[index].Payload, "Columns", from: 1, to: 2) };
            store.Write(states);

            var errors = new StringWriter();
            TextWriter previous = Console.Error;
            Console.SetError(errors);
            try
            {
                using var third = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location);
                Assert.Equal(Defaults, Call(third.Windows.OpenWindow(StateWindow.Id)!, nameof(StateWindow.Describe)));
            }
            finally
            {
                Console.SetError(previous);
            }

            string warning = Assert.Single(
                errors.ToString().Split(Environment.NewLine),
                line => line.Contains(typeof(StateWindow).FullName!, StringComparison.Ordinal));
            Assert.Contains("'Layout.Columns'", warning, StringComparison.Ordinal);
        }
        finally
        {
            if (Directory.Exists(directory))
                Directory.Delete(directory, recursive: true);
        }
    }

    [Fact]
    public void A_failed_restore_leaves_the_window_as_it_was()
    {
        EditorWindowEntry entry = Assert.Single(
            EditorDeclarationTable.Read(typeof(SplitWindow).Assembly, null)!.Windows,
            candidate => candidate.WindowType == typeof(SplitWindow));
        // `Kept` reads before `Spoiled`, whose integer becomes a float.
        byte[] payload = Retag(entry.Capture(new SplitWindow { Kept = 5, Spoiled = 6 }), "Spoiled", from: 1, to: 2);
        var window = new SplitWindow { Kept = 1, Spoiled = 2 };

        var error = Assert.Throws<TreeValueException>(() => entry.Restore(window, payload));

        Assert.Equal("Spoiled", error.Path);
        Assert.Equal((1, 2), (window.Kept, window.Spoiled));
    }

    // The tag byte after the one table key `key` in an AVAL payload: u32 key length, the key, the tag.
    private static byte[] Retag(byte[] payload, string key, byte from, byte to)
    {
        byte[] name = Encoding.UTF8.GetBytes(key);
        byte[] pattern = BitConverter.GetBytes(name.Length).Concat(name).Append(from).ToArray();
        int at = payload.AsSpan().IndexOf(pattern);
        Assert.True(at >= 0 && payload.AsSpan(at + 1).IndexOf(pattern) < 0, $"one '{key}' key in the payload");
        byte[] copy = payload.ToArray();
        copy[at + pattern.Length - 1] = to;
        return copy;
    }

    private static string? Call(EditorWindow window, string method) =>
        (string?)window.GetType().GetMethod(method)!.Invoke(window, null);

    public enum Mode { Edit, Play }

    [Serializable]
    public struct Layout
    {
        public int Columns;
        public string Label;
    }

    public interface IShape { }

    [Serializable]
    public sealed class Circle : IShape
    {
        public float Radius;
    }

    public sealed class SplitWindow : EditorWindow
    {
        public int Kept;
        public int Spoiled;
    }

    // A window over the kinds of state a reload keeps: a nested struct, a list, a dictionary
    // whose initializer picks its comparer, an enum, a private [SerializeField] field and two
    // [Reference] fields sharing one object.
    public sealed class StateWindow : EditorWindow
    {
        public const string Id = "acacia.tests.tree-state.window";

        public Layout Layout = new() { Columns = 2, Label = "grid" };
        public List<string> Recent = new() { "default" };
        public Dictionary<string, int> Widths = new(StringComparer.OrdinalIgnoreCase);
        public Mode Mode = Mode.Edit;
        [SerializeField] private string note = "default";
        [Reference] public IShape? First;
        [Reference] public IShape? Second;
        [NonSerialized] public int Transient;

        public void Fill()
        {
            Layout = new Layout { Columns = 3, Label = "wide" };
            Recent = new List<string> { "b", "a" };
            Widths["Name"] = 120;
            Mode = Mode.Play;
            note = "kept";
            var shared = new Circle { Radius = 2.5f };
            First = shared;
            Second = shared;
            Transient = 9;
        }

        public string Describe() => string.Join("|",
            Layout.Label + ":" + Layout.Columns,
            string.Join(",", Recent),
            ReferenceEquals(Widths.Comparer, StringComparer.OrdinalIgnoreCase) ? "ignore-case" : "other",
            string.Join(",", Widths.Select(pair => pair.Key + "=" + pair.Value)),
            Mode,
            note,
            First is Circle circle && ReferenceEquals(First, Second)
                ? "shared:" + circle.Radius.ToString(System.Globalization.CultureInfo.InvariantCulture)
                : First is null ? "none" : "apart",
            "transient=" + Transient);

        [OnCodeInitializing]
        private static void Register() =>
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor(Id, "Tree state", "Tests", DockArea.Right),
                () => new StateWindow());
    }
}
