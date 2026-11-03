using System.Numerics;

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

public enum EditorWindowInstances
{
    Single,
    Multiple,
}

public sealed record EditorWindowDescriptor(
    string Id,
    string Title,
    string Category,
    DockArea DefaultDockArea,
    EditorWindowInstances Instances = EditorWindowInstances.Single,
    IReadOnlyList<EditorWindowOpens>? Opens = null);

/// <summary>
/// An asset a window opens: its data type and its file extension, without the
/// dot. When several windows open one asset, the lowest <paramref name="Order"/> opens it.
/// </summary>
public sealed record EditorWindowOpens(string DataType, string Extension, int Order = 0);

public sealed record CommandDescriptor(
    string Id,
    string DisplayName,
    string Category,
    string Description);

public sealed record CommandContext(
    string CommandId,
    IReadOnlyDictionary<string, string> Arguments);

/// <summary>
/// A chord, as in <c>Ctrl+Shift+B</c>, that runs a command. With a
/// <paramref name="Context"/> window id it runs only while that window has
/// focus.
/// </summary>
public sealed record ShortcutBinding(
    string CommandId,
    string Shortcut,
    string? Context = null);

public sealed record MenuItemDescriptor(
    string Path,
    string CommandId,
    int Order);

/// <summary>Base class for C# editor windows rendered by the editor declaration UI.</summary>
public abstract class EditorWindow
{
    private TimeSpan updateInterval = TimeSpan.FromMilliseconds(100);

    public string Title { get; protected set; } = string.Empty;

    public Vector2 MinSize { get; protected set; } = new(240.0f, 120.0f);

    public Vector2 MaxSize { get; protected set; } = new(float.PositiveInfinity, float.PositiveInfinity);

    public bool HasUnsavedChanges { get; protected set; }

    public TimeSpan UpdateInterval
    {
        get => updateInterval;
        set => updateInterval = value > TimeSpan.Zero
            ? value
            : throw new ArgumentOutOfRangeException(nameof(value), "Window update intervals must be positive.");
    }

    public virtual void OnEnable()
    {
    }

    public virtual void OnDisable()
    {
    }

    /// <summary>Builds the window's UI after <see cref="OnEnable"/>, through the window's <paramref name="gui"/>.</summary>
    protected virtual void CreateGUI(EditorGui gui)
    {
    }

    internal void BuildGUI(EditorGui gui) => CreateGUI(gui);

    protected virtual void OnUpdate() { }

    internal void Update() => OnUpdate();

    public virtual void OnFocus()
    {
    }

    public virtual void OnLostFocus()
    {
    }

    public virtual void OnSelectionChanged()
    {
    }

    protected virtual void OnHierarchyChanged() { }
    protected virtual void OnProjectChanged() { }
    protected virtual void OnBecameVisible() { }
    protected virtual void OnBecameInvisible() { }

    /// <summary>
    /// The asset browser opened an asset this window declares in
    /// <see cref="EditorWindowDescriptor.Opens"/>: its id and its
    /// project-relative path. A window opened for the asset has run
    /// <see cref="CreateGUI"/>, but its document is not mounted yet.
    /// </summary>
    protected virtual void OnAssetOpened(string assetId, string path) { }

    internal void HierarchyChanged() => OnHierarchyChanged();
    internal void ProjectChanged() => OnProjectChanged();
    internal void BecameVisible() => OnBecameVisible();
    internal void BecameInvisible() => OnBecameInvisible();
    internal void AssetOpened(string assetId, string path) => OnAssetOpened(assetId, path);

    public void Repaint() => EditorApi.Invoke(EditorRoutes.WINDOWS_EDITOR_WINDOW_REPAINT, EditorApi.Arg("window", this));

    public void Close() => EditorApi.Invoke(EditorRoutes.WINDOWS_EDITOR_WINDOW_CLOSE, EditorApi.Arg("window", this));

    protected virtual string SaveChangesMessage => "Save your changes before closing?";

    protected virtual void SaveChanges() => HasUnsavedChanges = false;

    protected virtual void DiscardChanges() => HasUnsavedChanges = false;

    protected virtual void OnClosed() { }

    internal string CloseMessage => SaveChangesMessage;
    internal void Save() => SaveChanges();
    internal void Discard() => DiscardChanges();
    internal void Closed() => OnClosed();
    internal void MarkUnsaved() => HasUnsavedChanges = true;
}

public static class EditorWindowRegistry
{
    public static void Register<TWindow>(EditorWindowDescriptor descriptor, Func<TWindow> factory)
        where TWindow : EditorWindow => Register(typeof(TWindow), descriptor, factory);

    internal static void Register(Type windowType, EditorWindowDescriptor descriptor, Func<EditorWindow> factory) =>
        EditorApi.Invoke(
            EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_REGISTER,
            EditorApi.Arg("windowType", windowType),
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("factory", factory));

    public static IReadOnlyList<EditorWindowDescriptor> GetRegisteredWindows() =>
        EditorApi.Invoke<IReadOnlyList<EditorWindowDescriptor>>(EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS);

    public static void Close(string id) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_CLOSE, EditorApi.Arg("id", id));

    public static IReadOnlyList<string> GetOpenWindows() =>
        EditorApi.Invoke<IReadOnlyList<string>>(EditorRoutes.WINDOWS_EDITOR_WINDOW_REGISTRY_GET_OPEN_WINDOWS);
}

public static class EditorWindows
{
    public static TWindow Open<TWindow>() where TWindow : EditorWindow =>
        EditorApi.Invoke<TWindow>(EditorRoutes.WINDOWS_EDITOR_WINDOWS_OPEN, EditorApi.Arg("windowType", typeof(TWindow)));

    public static TWindow OpenNew<TWindow>() where TWindow : EditorWindow =>
        EditorApi.Invoke<TWindow>(EditorRoutes.WINDOWS_EDITOR_WINDOWS_OPEN_NEW, EditorApi.Arg("windowType", typeof(TWindow)));

    public static bool TryFind<TWindow>([System.Diagnostics.CodeAnalysis.NotNullWhen(true)] out TWindow? window)
        where TWindow : EditorWindow
    {
        window = EditorApi.Invoke<TWindow?>(EditorRoutes.WINDOWS_EDITOR_WINDOWS_TRY_FIND, EditorApi.Arg("windowType", typeof(TWindow)));
        return window is not null;
    }
}

public static class EditorCommands
{
    public static void Register(CommandDescriptor descriptor, Action<CommandContext> handler) =>
        EditorApi.Invoke(
            EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER,
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("handler", handler));

    public static void Execute(string commandId) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_EDITOR_COMMANDS_EXECUTE, EditorApi.Arg("commandId", commandId));

    public static void Execute(CommandContext context) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_EDITOR_COMMANDS_EXECUTE, EditorApi.Arg("context", context));

    public static IReadOnlyList<CommandDescriptor> GetRegisteredCommands() =>
        EditorApi.Invoke<IReadOnlyList<CommandDescriptor>>(EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_COMMANDS);

    public static IReadOnlyList<CommandDescriptor> Search(string query) =>
        EditorApi.Invoke<IReadOnlyList<CommandDescriptor>>(EditorRoutes.WINDOWS_EDITOR_COMMANDS_SEARCH, EditorApi.Arg("query", query));

    public static void RegisterMenuItem(MenuItemDescriptor descriptor) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER_MENU_ITEM, EditorApi.Arg("descriptor", descriptor));

    public static void RegisterShortcut(ShortcutBinding shortcut) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER_SHORTCUT, EditorApi.Arg("shortcut", shortcut));

    public static IReadOnlyList<MenuItemDescriptor> GetRegisteredMenuItems() =>
        EditorApi.Invoke<IReadOnlyList<MenuItemDescriptor>>(EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_MENU_ITEMS);

    public static IReadOnlyList<ShortcutBinding> GetRegisteredShortcuts() =>
        EditorApi.Invoke<IReadOnlyList<ShortcutBinding>>(EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_SHORTCUTS);
}

public static class Docking
{
    public static IReadOnlyList<DockLayout> GetLayouts() =>
        EditorApi.Invoke<IReadOnlyList<DockLayout>>(EditorRoutes.WINDOWS_DOCKING_GET_LAYOUTS);

    public static void SaveLayout(DockLayout layout) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_DOCKING_SAVE_LAYOUT, EditorApi.Arg("layout", layout));

    public static void LoadLayout(string id) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_DOCKING_LOAD_LAYOUT, EditorApi.Arg("id", id));

    public static void ResetLayout() =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_DOCKING_RESET_LAYOUT);

    public static void MoveWindow(string windowId, DockTarget target) =>
        EditorApi.Invoke(
            EditorRoutes.WINDOWS_DOCKING_MOVE_WINDOW,
            EditorApi.Arg("windowId", windowId),
            EditorApi.Arg("target", target));
}
