using System.ComponentModel;

namespace Acacia.Editor.CompilerServices;

/// <summary>The code and play-mode lifecycle points a static hook can run at.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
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
