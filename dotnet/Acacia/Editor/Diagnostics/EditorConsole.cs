namespace Acacia.Editor.Diagnostics;

public static class EditorConsole
{
    public static IReadOnlyList<ConsoleLogEntry> GetEntries(ConsoleLogFilter filter = default) =>
        EditorApi.Invoke<IReadOnlyList<ConsoleLogEntry>>(
            Routes.EDITOR_SESSION_CONSOLE_GET_ENTRIES,
            EditorApi.Arg("filter", filter)
        );

    public static void Clear() => EditorApi.Invoke(Routes.EDITOR_SESSION_CONSOLE_CLEAR);

    public static void SetErrorPauseEnabled(bool enabled) =>
        EditorApi.Invoke(
            Routes.EDITOR_SESSION_CONSOLE_SET_ERROR_PAUSE_ENABLED,
            EditorApi.Arg("enabled", enabled)
        );

    public static void SetCollapseEnabled(bool enabled) =>
        EditorApi.Invoke(
            Routes.EDITOR_SESSION_CONSOLE_SET_COLLAPSE_ENABLED,
            EditorApi.Arg("enabled", enabled)
        );

    public static void SetClearOnPlay(bool enabled) =>
        EditorApi.Invoke(Routes.EDITOR_SESSION_CONSOLE_SET_CLEAR_ON_PLAY, EditorApi.Arg("enabled", enabled));

    public static ConsoleCommandResult Execute(string commandLine) =>
        EditorApi.Invoke<ConsoleCommandResult>(
            Routes.EDITOR_SESSION_CONSOLE_EXECUTE,
            EditorApi.Arg("commandLine", commandLine)
        );

    public static IReadOnlyList<ConsoleCommand> GetCommands() =>
        EditorApi.Invoke<IReadOnlyList<ConsoleCommand>>(Routes.EDITOR_SESSION_CONSOLE_GET_COMMANDS);
}
