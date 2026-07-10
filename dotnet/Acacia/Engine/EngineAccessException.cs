namespace Acacia.Engine;

/// <summary>
/// The kind of engine-state misuse that raised an <see cref="EngineAccessException"/>.
/// The numeric values are an FFI contract: they are passed verbatim to the native
/// fatal channel (<c>acacia_script_report_engine_access_fatal</c>) and must stay in
/// sync with the Rust <c>EngineAccessViolation</c> discriminants.
/// </summary>
public enum EngineAccessViolation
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

/// <summary>
/// Thrown by the engine when user script code touches engine state it must not:
/// a destroyed node's field storage, a detached script's storage, or engine data
/// from off the engine's script-dispatch thread.
/// </summary>
/// <remarks>
/// This is a fatal contract violation, not a recoverable gameplay error. Ordinary
/// exceptions thrown from a script callback are logged and swallowed by
/// <see cref="ScriptBridge.Guard"/> so one buggy callback never tears down the
/// frame; this exception is treated differently. The guard routes it to a native
/// fatal channel that halts the world -- editor play mode stops and surfaces the
/// error, a standalone runtime aborts loudly -- rather than letting the game keep
/// running on corrupt or racing state.
///
/// It is public so it can be documented and caught for reporting or diagnostics,
/// but catching it to continue is unsupported: the world is torn down regardless.
/// The type is never thrown across the managed-to-native boundary; the guard
/// contains it and reports it, so no managed exception unwinds into native code.
/// </remarks>
public sealed class EngineAccessException : Exception
{
    /// <summary>Which engine-access contract was violated.</summary>
    public EngineAccessViolation Violation { get; }

    /// <summary>
    /// Packed bits of the offending script's node, or <c>0</c> when unknown. The
    /// low 32 bits are the node index; the high 32 bits are its generation.
    /// </summary>
    public ulong EntityBits { get; }

    /// <summary>
    /// The offending script's fully-qualified type name, or <c>null</c> when the
    /// type could not be determined.
    /// </summary>
    public string? ScriptTypeName { get; }

    /// <summary>
    /// Cached hash id of the offending script type, or <c>0</c> when unknown.
    /// Carried across the fatal channel for native-side diagnostics.
    /// </summary>
    internal ulong ScriptTypeId { get; }

    internal EngineAccessException(
        EngineAccessViolation violation,
        ulong entityBits,
        string? scriptTypeName,
        ulong scriptTypeId,
        string message)
        : base(message)
    {
        Violation = violation;
        EntityBits = entityBits;
        ScriptTypeName = scriptTypeName;
        ScriptTypeId = scriptTypeId;
    }

    /// <summary>
    /// Build the off-thread violation raised when a woven field accessor runs on a
    /// thread the engine did not mark as its script-dispatch thread.
    /// </summary>
    internal static EngineAccessException OffThread(Type scriptType, ulong entityBits, ulong scriptTypeId)
    {
        string typeName = scriptType.FullName ?? scriptType.Name;
        string message =
            $"Script '{typeName}' touched engine field storage from a thread that is not the " +
            "engine's script thread. Engine state may only be accessed during script callbacks " +
            "on the engine thread.";
        return new EngineAccessException(
            EngineAccessViolation.OffThread, entityBits, typeName, scriptTypeId, message);
    }

    /// <summary>
    /// Map a failed <c>acacia_script_get_blob_ptr</c> status to the corresponding
    /// violation and build an actionable message (including the native error
    /// detail for the status).
    /// </summary>
    internal static EngineAccessException ForBlobFailure(
        Type scriptType, ulong entityBits, ulong scriptTypeId, StatusCode status)
    {
        var violation = ViolationForStatus(status);
        string typeName = scriptType.FullName ?? scriptType.Name;
        string message = NativeErrors.Describe(
            $"Script '{typeName}' cannot access its field storage ({DescribeViolation(violation)})",
            status);
        return new EngineAccessException(violation, entityBits, typeName, scriptTypeId, message);
    }

    /// <summary>
    /// Map a failed <c>acacia_script_get_blob_ptr</c> status to the violation it
    /// represents. A dead node maps to <see cref="EngineAccessViolation.DeadEntity"/>;
    /// a missing script type or blob component maps to
    /// <see cref="EngineAccessViolation.DetachedScript"/>; a missing world pointer
    /// maps to <see cref="EngineAccessViolation.NoActiveWorld"/>. Extracted so the
    /// mapping is unit-testable without the native error-detail round-trip.
    /// </summary>
    internal static EngineAccessViolation ViolationForStatus(StatusCode status) => status switch
    {
        StatusCode.EntityDead => EngineAccessViolation.DeadEntity,
        StatusCode.ScriptNotFound => EngineAccessViolation.DetachedScript,
        StatusCode.ComponentNotFound => EngineAccessViolation.DetachedScript,
        StatusCode.InternalError => EngineAccessViolation.NoActiveWorld,
        _ => EngineAccessViolation.DetachedScript,
    };

    private static string DescribeViolation(EngineAccessViolation violation) => violation switch
    {
        EngineAccessViolation.DeadEntity => "the node was destroyed",
        EngineAccessViolation.DetachedScript => "the script is not attached to its node",
        EngineAccessViolation.OffThread => "accessed from a non-engine thread",
        EngineAccessViolation.NoActiveWorld => "no world is bound on this thread",
        _ => "engine-access violation",
    };
}
