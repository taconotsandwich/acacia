#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Raw inbound message slot drained from a per-type inbox. Mirrors the Rust
/// <c>FfiRawIncoming</c> record (24 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal struct FfiRawIncoming
{
    public ulong From;
    public byte Channel;
    public byte Pad0;
    public byte Pad1;
    public byte Pad2;
    public uint PayloadOffset;
    public uint PayloadLen;
    public uint Reserved;
}

/// <summary>
/// Atomic native lifecycle snapshot. Mirrors Rust <c>FfiSessionStatus</c>
/// (24 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct FfiSessionStatus
{
    public byte Role;
    public byte State;
    public fixed byte Pad0[6];
    public ulong Generation;
    public ulong EngineEventsDropped;
}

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

/// <summary>
/// Atomic authenticated ACJT principal snapshot (2088 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct FfiAuthenticatedIdentity
{
    public fixed byte Subject[16];
    public ulong IssuedAt;
    public ulong ExpiresAt;
    public ushort ClaimsLen;
    public fixed byte Pad[6];
    public fixed byte Claims[2048];
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiByteSlice
{
    public IntPtr Ptr;
    public int Len;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiReplicationBridgeLease
{
    public ulong LeaseId;
    public ulong Peer;
    public int PayloadLen;
    public uint Reserved;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiReplicationBridgeDisconnectLease
{
    public ulong RequestId;
    public ulong Peer;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiNetworkIdentity
{
    public ulong NetworkId;
    public ulong Owner;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiStandaloneQuicServer
{
    public ulong Handle;
    public ulong ValidatorLease;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiServerListener
{
    internal uint Transport;
    internal FfiByteSlice Address;
    internal FfiByteSlice Path;
    internal IntPtr Origins;
    internal int OriginCount;
    internal uint Security;
    internal IntPtr Certificates;
    internal int CertificateCount;
    internal FfiByteSlice PrivateKey;
}
#endif
