namespace Acacia.Editor.Windows;

public static class EditorCommands
{
    public static IDisposable Register(CommandDescriptor descriptor, Action<CommandContext> handler) =>
        EditorApi.NativeHost.Declarations.RegisterCommand(descriptor, handler);

    public static void Execute(string commandId) =>
        EditorApi.Invoke(RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE, EditorApi.Arg("commandId", commandId));

    public static void Execute(CommandContext context) =>
        EditorApi.Invoke(RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE, EditorApi.Arg("context", context));

    public static IReadOnlyList<CommandDescriptor> GetRegisteredCommands() =>
        EditorApi.Invoke<IReadOnlyList<CommandDescriptor>>(RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS);

    public static IReadOnlyList<CommandDescriptor> Search(string query) =>
        EditorApi.Invoke<IReadOnlyList<CommandDescriptor>>(
            RouteIds.EDITOR_WINDOW_COMMANDS_SEARCH,
            EditorApi.Arg("query", query)
        );

    public static IDisposable RegisterMenuItem(MenuItemDescriptor descriptor) =>
        EditorApi.NativeHost.Declarations.RegisterMenuItem(descriptor);

    public static IDisposable RegisterShortcut(ShortcutBinding shortcut) =>
        EditorApi.NativeHost.Declarations.RegisterShortcut(shortcut);

    public static IReadOnlyList<MenuItemDescriptor> GetRegisteredMenuItems() =>
        EditorApi.Invoke<IReadOnlyList<MenuItemDescriptor>>(RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_MENU_ITEMS);

    public static IReadOnlyList<ShortcutBinding> GetRegisteredShortcuts() =>
        EditorApi.Invoke<IReadOnlyList<ShortcutBinding>>(RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_SHORTCUTS);
}
