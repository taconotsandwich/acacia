// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

namespace Acacia.Engine.Networking;

internal static class NetStatus
{
    /// <summary>
    /// Throw a typed <see cref="NetException"/> if the FFI returned a
    /// non-zero status. The thread-local error buffer is drained and
    /// attached to the exception's message.
    /// </summary>
    /// <param name="status">The status the native call returned.</param>
    /// <param name="context">The name of the call, which starts the message.</param>
    /// <param name="payloadSize">The byte count of the payload the call was given, if it took one.</param>
    public static void ThrowIfError(uint status, string context, int payloadSize = 0)
    {
        if (status == 0)
            return;
        string detail = TakeLastError() ?? "(no detail)";
        throw new NetException(
            $"{context} failed: status={status} {DescribeStatus(status)} ({detail})",
            NetError.FromStatus(status, detail, payloadSize)
        );
    }

    public static void ConsumeAndIgnoreLastError()
    {
        // Drain the buffer so subsequent reads don't see stale text.
        _ = TakeLastError();
    }

    private static unsafe string? TakeLastError() =>
        NativeErrors.TakeLastError(&NativeMethods.acacia_net_get_last_error, &NativeMethods.acacia_net_clear_error);

    private static string DescribeStatus(uint status) =>
        status switch
        {
            0 => "Ok",
            4 => "InvalidArgument",
            100 => "IO",
            101 => "Codec",
            102 => "Backpressure",
            103 => "NotConnected",
            104 => "Conflict",
            105 => "Transport",
            106 => "AuthRejected",
            107 => "FrameTooLarge",
            110 => "NetMissing",
            111 => "WorldUnavailable",
            _ => "Unknown",
        };
}
