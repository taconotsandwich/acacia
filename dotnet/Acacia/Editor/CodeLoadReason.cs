namespace Acacia.Editor;

/// <summary>
/// Why managed editor code is being loaded in <see cref="OnCodeLoadedAttribute"/>
/// and <see cref="OnCodeInitializingAttribute"/> hooks.
/// </summary>
public enum CodeLoadReason
{
    /// <summary>The first time the open project's editor code loads since the project was opened.</summary>
    Initial,

    /// <summary>
    /// Any subsequent load of the open project's editor code, including recovery after a failed reload.
    /// </summary>
    Reload,
}
