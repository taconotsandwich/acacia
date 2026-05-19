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
    public string Title { get; protected set; } = string.Empty;

    public virtual void OnEnable()
    {
    }

    public virtual void OnDisable()
    {
    }

    public virtual void OnGUI()
    {
    }

    public void Repaint() => EditorApi.NotReady();

    public void Close() => EditorApi.NotReady();
}

/// <summary>Base class for explicit editor plugins.</summary>
public abstract class EditorPlugin
{
    public virtual void OnEnable(EditorPluginContext context)
    {
    }

    public virtual void OnDisable(EditorPluginContext context)
    {
    }
}

public sealed class EditorPluginContext
{
    internal EditorPluginContext()
    {
    }

    public void RegisterWindow<TWindow>(EditorWindowDescriptor descriptor, Func<TWindow> factory)
        where TWindow : EditorWindow =>
        EditorWindowRegistry.Register(descriptor, factory);

    public void RegisterCommand(CommandDescriptor descriptor, Action<CommandContext> handler) =>
        EditorCommands.Register(descriptor, handler);
}

public static class EditorWindowRegistry
{
    public static void Register<TWindow>(EditorWindowDescriptor descriptor, Func<TWindow> factory)
        where TWindow : EditorWindow =>
        EditorApi.NotReady();

    public static void Open(string id) => EditorApi.NotReady();

    public static void Close(string id) => EditorApi.NotReady();

    public static IReadOnlyList<string> GetOpenWindows() =>
        EditorApi.NotReady<IReadOnlyList<string>>();
}

public static class EditorCommands
{
    public static void Register(CommandDescriptor descriptor, Action<CommandContext> handler) =>
        EditorApi.NotReady();

    public static void Execute(string commandId) =>
        EditorApi.NotReady();

    public static IReadOnlyList<CommandDescriptor> Search(string query) =>
        EditorApi.NotReady<IReadOnlyList<CommandDescriptor>>();

    public static void RegisterMenuItem(MenuItemDescriptor descriptor) =>
        EditorApi.NotReady();

    public static void RegisterShortcut(ShortcutBinding shortcut) =>
        EditorApi.NotReady();
}

public static class Docking
{
    public static IReadOnlyList<DockLayout> GetLayouts() =>
        EditorApi.NotReady<IReadOnlyList<DockLayout>>();

    public static void SaveLayout(DockLayout layout) =>
        EditorApi.NotReady();

    public static void LoadLayout(string id) =>
        EditorApi.NotReady();

    public static void ResetLayout() =>
        EditorApi.NotReady();

    public static void MoveWindow(string windowId, DockTarget target) =>
        EditorApi.NotReady();
}
