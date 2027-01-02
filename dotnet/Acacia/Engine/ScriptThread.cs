namespace Acacia.Engine;

/// <summary>
/// The engine's script-thread marker.
/// </summary>
/// <remarks>
/// Script dispatch is single-threaded: the native runtime serializes every
/// managed lifecycle callback onto one thread so a single <c>World</c> pointer is
/// never exposed to two threads at once. <see cref="CompilerServices.ScriptBridge.Guard"/> marks
/// that thread on entry to every callback; the woven field accessors compare
/// against the marker before touching ECS-backed storage, so a field touched from
/// a user-spawned <c>Thread</c> or <c>Task</c> fails loudly with an
/// <see cref="EngineAccessException"/> instead of racing native storage.
///
/// The check is one thread-local read and is deliberately <b>not</b> gated by
/// <c>DEBUG</c> or <c>[Conditional]</c>: the guarantee must hold in release
/// builds, where a data race would otherwise be silent memory corruption. The
/// marker is sticky per thread (never cleared): a dispatch thread that marks
/// itself stays marked, which is correct even if the engine later dispatches on a
/// different thread, since that thread marks itself on its first callback.
/// </remarks>
internal static class ScriptThread
{
    [ThreadStatic]
    private static bool _isScriptThread;

    /// <summary>
    /// Mark the calling thread as an engine script-dispatch thread. Called by
    /// <see cref="CompilerServices.ScriptBridge.Guard"/> at each managed callback entry; idempotent
    /// and cheap (a single thread-local write).
    /// </summary>
    internal static void MarkCurrent() => _isScriptThread = true;

    /// <summary>
    /// <c>true</c> when the calling thread is an engine script-dispatch thread. A
    /// single thread-local read; safe to call on the woven per-access hot path.
    /// </summary>
    internal static bool IsCurrent => _isScriptThread;
}
