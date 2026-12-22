namespace Acacia.Editor.Diagnostics;

public static class EditorProfiler
{
    public static ProfilerTarget Target
    {
        get => EditorApi.Invoke<ProfilerTarget>(Routes.EDITOR_SESSION_PROFILER_TARGET);
        set => EditorApi.Invoke(Routes.EDITOR_SESSION_PROFILER_TARGET, EditorApi.Arg("value", value));
    }

    public static ProfilerConfig Config
    {
        get => EditorApi.Invoke<ProfilerConfig>(Routes.EDITOR_SESSION_PROFILER_CONFIG);
        set => EditorApi.Invoke(Routes.EDITOR_SESSION_PROFILER_CONFIG, EditorApi.Arg("value", value));
    }

    public static ProfilerSnapshot GetSnapshot(ulong? frameId = null) =>
        frameId is { } frame
            ? EditorApi.Invoke<ProfilerSnapshot>(
                Routes.EDITOR_SESSION_PROFILER_GET_SNAPSHOT,
                EditorApi.Arg("frameId", frame)
            )
            : EditorApi.Invoke<ProfilerSnapshot>(Routes.EDITOR_SESSION_PROFILER_GET_SNAPSHOT);

    public static ProfilerFrame GetFrame(ulong frameId) =>
        EditorApi.Invoke<ProfilerFrame>(
            Routes.EDITOR_SESSION_PROFILER_GET_FRAME,
            EditorApi.Arg("frameId", frameId)
        );

    public static IReadOnlyList<ProfilerFrame> GetFrames(ProfilerFrameRange range) =>
        EditorApi.Invoke<IReadOnlyList<ProfilerFrame>>(
            Routes.EDITOR_SESSION_PROFILER_GET_FRAMES,
            EditorApi.Arg("range", range)
        );

    public static void Clear() => EditorApi.Invoke(Routes.EDITOR_SESSION_PROFILER_CLEAR);

    public static void Pause() => EditorApi.Invoke(Routes.EDITOR_SESSION_PROFILER_PAUSE);

    public static void Resume() => EditorApi.Invoke(Routes.EDITOR_SESSION_PROFILER_RESUME);

    public static string ExportChromeTrace(ProfilerFrameRange range) =>
        EditorApi.Invoke<string>(
            Routes.EDITOR_SESSION_PROFILER_EXPORT_CHROME_TRACE,
            EditorApi.Arg("range", range)
        );
}
