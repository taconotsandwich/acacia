// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

namespace Acacia.Engine.Networking;

/// <summary>
/// Immutable snapshot of the native network runtime counters. Counters are
/// monotonic until the world-owned network session is rebuilt.
/// </summary>
public readonly record struct NetStats(
    long ConnectCommands,
    long CancelConnectCommands,
    long DisconnectCommands,
    long SendCommands,
    long BroadcastCommands,
    long CommandBackpressure,
    long CommandByteBackpressure,
    long CommandDisconnected,
    long TransportErrors,
    long ConnectionsOpened,
    long ConnectionsClosed,
    long FramesSent,
    long BytesSent,
    long TransportPayloadsReceived,
    long BytesReceived,
    long FramesReceived,
    long FrameDecodeErrors,
    long PartialFrames,
    long UnknownMessageIds,
    long RawMessagesRouted,
    long RawInboxMessagesDropped,
    long RawInboxBytesDropped,
    long TypedMessagesRouted,
    long TypedInboxMessagesDropped,
    long TypedInboxBytesDropped,
    long TypedDecodeErrors,
    long TapMessagesDropped,
    long TapBytesDropped
);
