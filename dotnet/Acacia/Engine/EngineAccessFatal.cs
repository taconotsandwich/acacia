namespace Acacia.Engine;

/// <summary>
/// The managed-to-native fatal channel for engine-access violations.
/// </summary>
/// <remarks>
/// When a script callback throws <see cref="EngineAccessException"/>,
/// <see cref="CompilerServices.ScriptBridge.Guard"/> reports it here instead of swallowing it. The
/// native runtime records the report and halts the world loudly on the next
/// dispatch step (editor play mode stops; a standalone runtime aborts). Reporting
/// never throws and never rethrows, so no managed exception unwinds across the FFI
/// boundary -- doing so would be undefined behaviour under NativeAOT.
/// </remarks>
internal static class EngineAccessFatal
{
    /// <summary>
    /// Test seam. When non-null, reports are routed here instead of to the native
    /// FFI, so <see cref="CompilerServices.ScriptBridge.Guard"/>'s classification can be verified in
    /// unit tests without a live native runtime. Never set in production.
    /// </summary>
    internal static Action<EngineAccessException>? TestSink;

    /// <summary>
    /// Report an engine-access fatal. Routes to <see cref="TestSink"/> when set,
    /// otherwise to the native fatal FFI. Best-effort and non-throwing: a failure
    /// to report must not itself unwind across the boundary.
    /// </summary>
    internal static void Report(EngineAccessException ex)
    {
        var sink = TestSink;
        if (sink is not null)
        {
            sink(ex);
            return;
        }

        try
        {
            ReportToNative(ex);
        }
        catch (Exception reportEx)
        {
            // The fatal is already being surfaced natively on the next dispatch
            // step in the common case; if the report call itself failed, log it
            // rather than let anything unwind into native code.
            Console.Error.WriteLine($"[Acacia] Failed to report engine-access fatal to the native channel: {reportEx}");
        }
    }

    private static unsafe void ReportToNative(EngineAccessException ex)
    {
        byte[] messageBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(ex.Message);
        fixed (byte* messagePtr = messageBytes)
        {
            NativeMethods.acacia_script_report_engine_access_fatal(
                ex.EntityBits,
                ex.ScriptTypeId,
                (uint)ex.Violation,
                (IntPtr)messagePtr,
                messageBytes.Length
            );
        }
    }
}
