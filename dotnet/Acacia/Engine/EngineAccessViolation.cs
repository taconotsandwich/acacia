namespace Acacia.Engine;

/// <summary>
/// The kind of engine-state misuse that raised an <see cref="EngineAccessException"/>.
/// The numeric values are an FFI contract: they are passed verbatim to the native
/// fatal channel (<c>acacia_script_report_engine_access_fatal</c>) and must stay in
/// sync with the Rust <c>EngineAccessViolation</c> discriminants.
/// </summary>
internal enum EngineAccessViolation
{
    /// <summary>The script's node was destroyed; its field storage no longer exists.</summary>
    DeadEntity = 0,

    /// <summary>The script is not attached to its node (detached, or never attached).</summary>
    DetachedScript = 1,

    /// <summary>
    /// Engine field storage was touched from a thread other than the engine's
    /// script-dispatch thread.
    /// </summary>
    OffThread = 2,

    /// <summary>
    /// No engine world is bound on the current thread (storage accessed outside a
    /// script dispatch window).
    /// </summary>
    NoActiveWorld = 3,
}
