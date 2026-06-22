using System.Numerics;
using Acacia.UI;

namespace Acacia.Editor.Windows;

public enum DockArea
{
    Left,
    Right,
    Top,
    Bottom,
    Center,
    Floating,
}

public readonly record struct DockTarget(string WindowId, DockArea Area);

public sealed record DockLayout(string Id, string Name, string SerializedLayout);

public sealed record EditorWindowDescriptor(
    string Id,
    string Title,
    string Category,
    DockArea DefaultDockArea);

public sealed record CommandDescriptor(
    string Id,
    string DisplayName,
    string Category,
    string Description);

public sealed record CommandContext(
    string CommandId,
    IReadOnlyDictionary<string, string> Arguments);

public sealed record ShortcutBinding(
    string CommandId,
    string Shortcut);

public sealed record MenuItemDescriptor(
    string Path,
    string CommandId,
    int Order);

/// <summary>Base class for C# editor windows rendered by the editor declaration UI.</summary>
public abstract class EditorWindow
{
    private readonly UiPanel panel = new();

    public UiPanel Panel => panel;

    public VisualElement Root => panel.Root;

    public string Title { get; protected set; } = string.Empty;

    public Vector2 MinSize { get; protected set; } = new(240.0f, 120.0f);

    public Vector2 MaxSize { get; protected set; } = new(float.PositiveInfinity, float.PositiveInfinity);

    public bool HasUnsavedChanges { get; protected set; }

    public virtual void OnEnable()
    {
    }

    public virtual void OnDisable()
    {
    }

    public virtual void CreateGUI()
    {
    }

    public virtual void OnFocus()
    {
    }

    public virtual void OnLostFocus()
    {
    }

    public virtual void OnSelectionChanged()
    {
    }

    public void Repaint() => EditorApi.NotReady(EditorApi.Arg("window", this));

    public void Close() => EditorApi.NotReady(EditorApi.Arg("window", this));

    public void SaveChanges() => EditorApi.NotReady(EditorApi.Arg("window", this));

    public void DiscardChanges() => EditorApi.NotReady(EditorApi.Arg("window", this));
}

public static class EditorWindowRegistry
{
    public static void Register<TWindow>(EditorWindowDescriptor descriptor, Func<TWindow> factory)
        where TWindow : EditorWindow =>
        EditorApi.NotReady(
            EditorApi.Arg("windowType", typeof(TWindow)),
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("factory", factory));

    public static IReadOnlyList<EditorWindowDescriptor> GetRegisteredWindows() =>
        EditorApi.NotReady<IReadOnlyList<EditorWindowDescriptor>>();

    public static void Open(string id) =>
        EditorApi.NotReady(EditorApi.Arg("id", id));

    public static void Close(string id) =>
        EditorApi.NotReady(EditorApi.Arg("id", id));

    public static IReadOnlyList<string> GetOpenWindows() =>
        EditorApi.NotReady<IReadOnlyList<string>>();
}

public static class EditorCommands
{
    public static void Register(CommandDescriptor descriptor, Action<CommandContext> handler) =>
        EditorApi.NotReady(
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("handler", handler));

    public static void Execute(string commandId) =>
        EditorApi.NotReady(EditorApi.Arg("commandId", commandId));

    public static void Execute(CommandContext context) =>
        EditorApi.NotReady(EditorApi.Arg("context", context));

    public static IReadOnlyList<CommandDescriptor> GetRegisteredCommands() =>
        EditorApi.NotReady<IReadOnlyList<CommandDescriptor>>();

    public static IReadOnlyList<CommandDescriptor> Search(string query) =>
        EditorApi.NotReady<IReadOnlyList<CommandDescriptor>>(EditorApi.Arg("query", query));

    public static void RegisterMenuItem(MenuItemDescriptor descriptor) =>
        EditorApi.NotReady(EditorApi.Arg("descriptor", descriptor));

    public static void RegisterShortcut(ShortcutBinding shortcut) =>
        EditorApi.NotReady(EditorApi.Arg("shortcut", shortcut));

    public static IReadOnlyList<MenuItemDescriptor> GetRegisteredMenuItems() =>
        EditorApi.NotReady<IReadOnlyList<MenuItemDescriptor>>();

    public static IReadOnlyList<ShortcutBinding> GetRegisteredShortcuts() =>
        EditorApi.NotReady<IReadOnlyList<ShortcutBinding>>();
}

public static class Docking
{
    public static IReadOnlyList<DockLayout> GetLayouts() =>
        EditorApi.NotReady<IReadOnlyList<DockLayout>>();

    public static void SaveLayout(DockLayout layout) =>
        EditorApi.NotReady(EditorApi.Arg("layout", layout));

    public static void LoadLayout(string id) =>
        EditorApi.NotReady(EditorApi.Arg("id", id));

    public static void ResetLayout() =>
        EditorApi.NotReady();

    public static void MoveWindow(string windowId, DockTarget target) =>
        EditorApi.NotReady(
            EditorApi.Arg("windowId", windowId),
            EditorApi.Arg("target", target));
}
