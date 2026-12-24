namespace Acacia.Editor;

/// <summary>Global editor application facade.</summary>
public static class EditorApplication
{
    public static EditorSession Session => EditorApi.Invoke<EditorSession>(RouteIds.EDITOR_SESSION_APPLICATION_SUMMARY);

    public static PlayModeState PlayModeState =>
        EditorApi.Invoke<PlayModeState>(RouteIds.EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE);

    public static bool IsPlaying => PlayModeState is PlayModeState.Playing or PlayModeState.Paused;

    public static bool IsPaused => PlayModeState is PlayModeState.Paused;

    /// <summary>
    /// Runs on the editor thread at every editor tick, in the order the
    /// handlers subscribed. A handler that throws is reported and the others
    /// still run. The subscriptions belong to the editor session that loaded
    /// the code and are dropped when that code unloads.
    /// </summary>
    public static event Action? Update
    {
        add
        {
            if (value is not null)
            {
                Context.AddUpdate(value);
            }
        }
        remove
        {
            if (value is not null)
            {
                Context.RemoveUpdate(value);
            }
        }
    }

    /// <summary>
    /// Run <paramref name="callback"/> once on the editor thread at the next
    /// editor tick. A callback that throws is reported. A callback still
    /// waiting when the code unloads never runs.
    /// </summary>
    public static void DelayCall(Action callback)
    {
        var context = Context;
        ArgumentNullException.ThrowIfNull(callback);
        context.Delay(callback);
    }

    /// <summary>
    /// Cancelled when the editor code that reads it begins to unload, for a
    /// reload or for the editor shutting down. The work the code started then
    /// has a few seconds to end, and the editor runs what it resumes. Work
    /// still pending after that is cut off and reported: what it awaits never
    /// resumes and its <c>finally</c> blocks do not run. Pass it to the
    /// asynchronous calls an editor callback makes, or stop when it is
    /// cancelled.
    /// </summary>
    public static CancellationToken Stopping => Context.Stopping;

    public static void EnterPlayMode() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE);

    public static void PausePlayMode() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_PAUSE_PLAY_MODE);

    public static void StepFrame() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_STEP_FRAME);

    public static void ExitPlayMode() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_EXIT_PLAY_MODE);

    public static void SaveCurrentWorld() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_SAVE_CURRENT_WORLD);

    public static void SaveAll() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_SAVE_ALL);

    public static void RepaintAll() => EditorApi.Invoke(RouteIds.EDITOR_WINDOW_APPLICATION_REPAINT_ALL);

    private static EditorSessionContext Context =>
#if !ACACIA_ENGINE_PACKAGE_FILTERED || (ACACIA_ENGINE_PACKAGE_ACACIA_UI && ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING)
        EditorApi.NativeHost.Context;
#else
        throw new EditorBridgeUnavailableException(
            "The selected managed packages do not include the editor authoring transport."
        );
#endif
}
