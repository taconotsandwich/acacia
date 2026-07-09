using Acacia.Engine;
using Acacia.UI;

namespace Acacia.Editor.UI;

public enum EditorPanelDock
{
    Left,
    Right,
    Top,
    Bottom,
    Center,
    Floating,
}

public sealed record EditorPanelDescriptor(
    string Id,
    string Title,
    EditorPanelDock DefaultDock,
    string? DocumentPath = null);

public sealed record UiDocumentChangeEvent(
    UiDocument Document,
    VisualElement Element,
    string Name);

public static class EditorPanels
{
    public static event Action<UiDocumentChangeEvent>? Changed;

    public static IReadOnlyList<UiPanel> OpenPanels =>
        EditorApi.NotReady<IReadOnlyList<UiPanel>>();

    public static UiPanel Open(string id) =>
        EditorApi.NotReady<UiPanel>(EditorApi.Arg("id", id));

    public static UiPanel OpenDocument(string path) =>
        EditorApi.NotReady<UiPanel>(EditorApi.Arg("path", path));

    public static UiPanel ParseDocument(string markup, string name = "Untitled") =>
        EditorApi.NotReady<UiPanel>(
            EditorApi.Arg("markup", markup),
            EditorApi.Arg("name", name));

    public static void Register(EditorPanelDescriptor descriptor, Func<UiPanel> factory) =>
        EditorApi.NotReady(
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("factory", factory));

    internal static void RaiseChanged(UiDocumentChangeEvent changed) => Changed?.Invoke(changed);
}

public static class EditorTheme
{
    public static StyleSheet ActiveStyleSheet
    {
        get => EditorApi.NotReady<StyleSheet>();
        set => EditorApi.NotReady(EditorApi.Arg("value", value));
    }

    public static string GetVariable(string name) =>
        EditorApi.NotReady<string>(EditorApi.Arg("name", name));

    public static void SetVariable(string name, string value) =>
        EditorApi.NotReady(
            EditorApi.Arg("name", name),
            EditorApi.Arg("value", value));
}
