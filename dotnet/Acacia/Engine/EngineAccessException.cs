namespace Acacia.Engine;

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

}
