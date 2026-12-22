namespace Acacia.Editor;

/// <summary>Global editor application facade.</summary>
public static class EditorApplication
{
    public static EditorSession Session => EditorApi.Invoke<EditorSession>(RouteIds.EDITOR_SESSION_APPLICATION_SUMMARY);

    public static PlayModeState PlayModeState =>
        EditorApi.Invoke<PlayModeState>(RouteIds.EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE);

    public static bool IsPlaying => PlayModeState is PlayModeState.Playing or PlayModeState.Paused;

    public static bool IsPaused => PlayModeState is PlayModeState.Paused;

    public static void EnterPlayMode() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE);

    public static void PausePlayMode() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_PAUSE_PLAY_MODE);

    public static void StepFrame() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_STEP_FRAME);

    public static void ExitPlayMode() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_EXIT_PLAY_MODE);

    public static void SaveCurrentWorld() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_SAVE_CURRENT_WORLD);

    public static void SaveAll() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_APPLICATION_SAVE_ALL);

    public static void RepaintAll() => EditorApi.Invoke(RouteIds.EDITOR_WINDOW_APPLICATION_REPAINT_ALL);
}
