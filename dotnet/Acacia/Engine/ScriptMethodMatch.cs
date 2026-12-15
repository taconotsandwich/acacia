namespace Acacia.Engine;

/// <summary>
/// How a script type name matched a method table. The values are the native
/// <c>ScriptMethodMatch</c> values, so the timeline binder compares both languages directly.
/// </summary>
internal enum ScriptMethodMatch : uint
{
    None = 0,
    FullName = 1,
    SimpleName = 2,

    /// <summary>More than one script type owns the simple name; only their full names resolve.</summary>
    SharedSimpleName = 3,
}
