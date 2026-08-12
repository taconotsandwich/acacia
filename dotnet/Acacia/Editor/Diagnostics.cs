namespace Acacia.Editor.Diagnostics;

public enum ConsoleLogLevel
{
    Verbose,
    Log,
    Warning,
    Error,
    Assert,
}

public sealed record ConsoleLogEntry(
    long Id,
    DateTimeOffset Timestamp,
    ulong Frame,
    ConsoleLogLevel Level,
    string Category,
    string Message,
    string Source,
    string? StackTrace);

public readonly record struct ConsoleLogFilter(
    ConsoleLogLevel? MinimumLevel = null,
    string? Search = null,
    string? Category = null,
    bool IncludeCollapsed = false);

public sealed record ConsoleCommand(
    string Id,
    string DisplayName,
    string Description,
    string Usage);

public sealed record ConsoleCommandContext(
    string CommandLine,
    IReadOnlyList<string> Arguments);

public sealed record ConsoleCommandResult(
    bool Success,
    string Message);

public static class EditorConsole
{
    public static event Action<ConsoleLogEntry>? EntryReceived;

    public static IReadOnlyList<ConsoleLogEntry> GetEntries(ConsoleLogFilter filter = default) =>
        EditorApi.Invoke<IReadOnlyList<ConsoleLogEntry>>(EditorRoutes.DIAGNOSTICS_EDITOR_CONSOLE_GET_ENTRIES, EditorApi.Arg("filter", filter));

    public static void Clear() => EditorApi.Invoke(EditorRoutes.DIAGNOSTICS_EDITOR_CONSOLE_CLEAR);

    public static void SetErrorPauseEnabled(bool enabled) =>
        EditorApi.Invoke(EditorRoutes.DIAGNOSTICS_EDITOR_CONSOLE_SET_ERROR_PAUSE_ENABLED, EditorApi.Arg("enabled", enabled));

    public static void SetCollapseEnabled(bool enabled) =>
        EditorApi.Invoke(EditorRoutes.DIAGNOSTICS_EDITOR_CONSOLE_SET_COLLAPSE_ENABLED, EditorApi.Arg("enabled", enabled));

    public static void SetClearOnPlay(bool enabled) =>
        EditorApi.Invoke(EditorRoutes.DIAGNOSTICS_EDITOR_CONSOLE_SET_CLEAR_ON_PLAY, EditorApi.Arg("enabled", enabled));

    public static ConsoleCommandResult Execute(string commandLine) =>
        EditorApi.Invoke<ConsoleCommandResult>(EditorRoutes.DIAGNOSTICS_EDITOR_CONSOLE_EXECUTE, EditorApi.Arg("commandLine", commandLine));

    public static IReadOnlyList<ConsoleCommand> GetCommands() =>
        EditorApi.Invoke<IReadOnlyList<ConsoleCommand>>(EditorRoutes.DIAGNOSTICS_EDITOR_CONSOLE_GET_COMMANDS);

    internal static void RaiseEntryReceived(ConsoleLogEntry entry) => EntryReceived?.Invoke(entry);
}

public enum ProfilerDetailLevel
{
    Minimal,
    Standard,
    Detailed,
}

public sealed record ProfilerConfig(
    bool Enabled,
    ProfilerDetailLevel DetailLevel,
    bool GpuProfiling,
    int RingBufferCapacity);

public sealed record ProfilerMarker(
    string Name,
    string Category,
    double StartMilliseconds,
    double DurationMilliseconds,
    int ThreadIndex);

public sealed record ProfilerFrame(
    ulong Frame,
    double CpuMilliseconds,
    double GpuMilliseconds,
    IReadOnlyList<ProfilerMarker> Markers);

public readonly record struct ProfilerFrameRange(ulong StartFrame, ulong EndFrame);

public static class EditorProfiler
{
    public static event Action<ProfilerFrame>? FrameReceived;

    public static ProfilerConfig Config
    {
        get => EditorApi.Invoke<ProfilerConfig>(EditorRoutes.DIAGNOSTICS_EDITOR_PROFILER_CONFIG);
        set => EditorApi.Invoke(EditorRoutes.DIAGNOSTICS_EDITOR_PROFILER_CONFIG, EditorApi.Arg("value", value));
    }

    public static ProfilerFrame GetFrame(ulong frameId) =>
        EditorApi.Invoke<ProfilerFrame>(EditorRoutes.DIAGNOSTICS_EDITOR_PROFILER_GET_FRAME, EditorApi.Arg("frameId", frameId));

    public static IReadOnlyList<ProfilerFrame> GetFrames(ProfilerFrameRange range) =>
        EditorApi.Invoke<IReadOnlyList<ProfilerFrame>>(EditorRoutes.DIAGNOSTICS_EDITOR_PROFILER_GET_FRAMES, EditorApi.Arg("range", range));

    public static void Clear() => EditorApi.Invoke(EditorRoutes.DIAGNOSTICS_EDITOR_PROFILER_CLEAR);

    public static void Pause() => EditorApi.Invoke(EditorRoutes.DIAGNOSTICS_EDITOR_PROFILER_PAUSE);

    public static void Resume() => EditorApi.Invoke(EditorRoutes.DIAGNOSTICS_EDITOR_PROFILER_RESUME);

    public static string ExportChromeTrace(ProfilerFrameRange range) =>
        EditorApi.Invoke<string>(EditorRoutes.DIAGNOSTICS_EDITOR_PROFILER_EXPORT_CHROME_TRACE, EditorApi.Arg("range", range));

    internal static void RaiseFrameReceived(ProfilerFrame frame) => FrameReceived?.Invoke(frame);
}
