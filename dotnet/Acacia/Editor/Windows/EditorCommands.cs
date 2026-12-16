namespace Acacia.Editor.Windows;

public static class EditorCommands
{
    public static void Register(CommandDescriptor descriptor, Action<CommandContext> handler) =>
        EditorApi.Invoke(
            EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER,
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("handler", handler)
        );

    public static void Execute(string commandId) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_EDITOR_COMMANDS_EXECUTE, EditorApi.Arg("commandId", commandId));

    public static void Execute(CommandContext context) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_EDITOR_COMMANDS_EXECUTE, EditorApi.Arg("context", context));

    public static IReadOnlyList<CommandDescriptor> GetRegisteredCommands() =>
        EditorApi.Invoke<IReadOnlyList<CommandDescriptor>>(
            EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_COMMANDS
        );

    public static IReadOnlyList<CommandDescriptor> Search(string query) =>
        EditorApi.Invoke<IReadOnlyList<CommandDescriptor>>(
            EditorRoutes.WINDOWS_EDITOR_COMMANDS_SEARCH,
            EditorApi.Arg("query", query)
        );

    public static void RegisterMenuItem(MenuItemDescriptor descriptor) =>
        EditorApi.Invoke(
            EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER_MENU_ITEM,
            EditorApi.Arg("descriptor", descriptor)
        );

    public static void RegisterShortcut(ShortcutBinding shortcut) =>
        EditorApi.Invoke(EditorRoutes.WINDOWS_EDITOR_COMMANDS_REGISTER_SHORTCUT, EditorApi.Arg("shortcut", shortcut));

    public static IReadOnlyList<MenuItemDescriptor> GetRegisteredMenuItems() =>
        EditorApi.Invoke<IReadOnlyList<MenuItemDescriptor>>(
            EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_MENU_ITEMS
        );

    public static IReadOnlyList<ShortcutBinding> GetRegisteredShortcuts() =>
        EditorApi.Invoke<IReadOnlyList<ShortcutBinding>>(EditorRoutes.WINDOWS_EDITOR_COMMANDS_GET_REGISTERED_SHORTCUTS);
}
