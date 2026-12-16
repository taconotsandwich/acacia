namespace Acacia.Editor;

/// <summary>Global editor application facade.</summary>
public static class EditorApplication
{
    public static EditorSession Session => EditorApi.Invoke<EditorSession>(EditorRoutes.EDITOR_APPLICATION_SESSION);

    public static PlayModeState PlayModeState =>
        EditorApi.Invoke<PlayModeState>(EditorRoutes.EDITOR_APPLICATION_PLAY_MODE_STATE);

    public static bool IsPlaying => PlayModeState is PlayModeState.Playing or PlayModeState.Paused;

    public static bool IsPaused => PlayModeState is PlayModeState.Paused;

    public static void EnterPlayMode() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_ENTER_PLAY_MODE);

    public static void PausePlayMode() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_PAUSE_PLAY_MODE);

    public static void StepFrame() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_STEP_FRAME);

    public static void ExitPlayMode() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_EXIT_PLAY_MODE);

    public static void SaveCurrentWorld() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_SAVE_CURRENT_WORLD);

    public static void SaveAll() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_SAVE_ALL);

    public static void RepaintAll() => EditorApi.Invoke(EditorRoutes.EDITOR_APPLICATION_REPAINT_ALL);
}
