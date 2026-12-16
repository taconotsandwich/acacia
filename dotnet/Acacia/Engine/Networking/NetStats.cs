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
    ulong ConnectCommands,
    ulong CancelConnectCommands,
    ulong DisconnectCommands,
    ulong SendCommands,
    ulong BroadcastCommands,
    ulong CommandBackpressure,
    ulong CommandByteBackpressure,
    ulong CommandDisconnected,
    ulong TransportErrors,
    ulong ConnectionsOpened,
    ulong ConnectionsClosed,
    ulong FramesSent,
    ulong BytesSent,
    ulong TransportPayloadsReceived,
    ulong BytesReceived,
    ulong FramesReceived,
    ulong FrameDecodeErrors,
    ulong PartialFrames,
    ulong UnknownMessageIds,
    ulong RawMessagesRouted,
    ulong RawInboxMessagesDropped,
    ulong RawInboxBytesDropped,
    ulong TypedMessagesRouted,
    ulong TypedInboxMessagesDropped,
    ulong TypedInboxBytesDropped,
    ulong TypedDecodeErrors,
    ulong TapMessagesDropped,
    ulong TapBytesDropped
);
