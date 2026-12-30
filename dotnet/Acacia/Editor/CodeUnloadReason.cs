namespace Acacia.Editor;

/// <summary>
/// Why managed editor code is being unloaded in <see cref="OnCodeDeinitializingAttribute"/>
/// and <see cref="OnCodeUnloadingAttribute"/> hooks.
/// </summary>
public enum CodeUnloadReason
{
    /// <summary>Unloading to replace the code during a reload, even if the replacement later fails to start.</summary>
    Reload,

    /// <summary>Unloading because the editor is shutting down or the open project is closing or switching.</summary>
    Shutdown,
}
