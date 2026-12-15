// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

namespace Acacia.Engine.Networking;

/// <summary>Exception raised when a network FFI call fails.</summary>
public sealed class NetException : Exception
{
    public NetError Error { get; }

    internal NetException(string message, NetError error)
        : base(message)
    {
        Error = error;
    }
}
