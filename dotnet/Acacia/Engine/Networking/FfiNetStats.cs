#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

/// <summary>
/// Atomic native runtime-counter snapshot. Mirrors Rust <c>FfiNetStats</c>
/// (224 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal struct FfiNetStats
{
    public ulong ConnectCommands;
    public ulong CancelConnectCommands;
    public ulong DisconnectCommands;
    public ulong SendCommands;
    public ulong BroadcastCommands;
    public ulong CommandBackpressure;
    public ulong CommandByteBackpressure;
    public ulong CommandDisconnected;
    public ulong TransportErrors;
    public ulong ConnectionsOpened;
    public ulong ConnectionsClosed;
    public ulong FramesSent;
    public ulong BytesSent;
    public ulong TransportPayloadsReceived;
    public ulong BytesReceived;
    public ulong FramesReceived;
    public ulong FrameDecodeErrors;
    public ulong PartialFrames;
    public ulong UnknownMessageIds;
    public ulong RawMessagesRouted;
    public ulong RawInboxMessagesDropped;
    public ulong RawInboxBytesDropped;
    public ulong TypedMessagesRouted;
    public ulong TypedInboxMessagesDropped;
    public ulong TypedInboxBytesDropped;
    public ulong TypedDecodeErrors;
    public ulong TapMessagesDropped;
    public ulong TapBytesDropped;
}
#endif
