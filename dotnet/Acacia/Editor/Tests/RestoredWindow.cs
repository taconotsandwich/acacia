using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Tests;

// Kept across a reload: the public and [SerializeField] fields. Not kept:
// the [NonSerialized] ones, which start fresh in the new instance.
public sealed class RestoredWindow : EditorWindow
{
    public const string Id = "acacia.tests.reload.window";

    public int Count;

    [SerializeField]
    private string label = "default";

    [NonSerialized]
    public int Transient;

    [NonSerialized]
    public string SeenOnEnable = "";

    protected override void OnEnable() => SeenOnEnable = $"{Count}|{label}|{Transient}";

    [OnCodeInitializing]
    private static void Register() =>
        EditorWindowRegistry.Register(new EditorWindowDescriptor(Id, "Restored", "Tests", DockArea.Right), () =>
            new RestoredWindow()
        );
}
