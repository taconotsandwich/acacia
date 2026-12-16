namespace Acacia.Editor;

/// <summary>The code and play-mode lifecycle points a static hook can run at.</summary>
public enum EditorHook
{
    CodeDeinitializing,
    CodeUnloading,
    CodeLoaded,
    CodeInitializing,
    ExitingEditMode,
    ExitingPlayMode,
    EnteringEditMode,
}
