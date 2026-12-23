// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

namespace Acacia.Engine.Networking;

internal interface IReplicationBridge
{
    bool IsWorldAvailable { get; }
    ulong MessageTypeId { get; }
    uint SetSession(ReplicationBridgeRole role);
    uint PeerConnected(ulong peer, ulong localClient);
    uint PeerDisconnected(ulong peer);
    uint LeaseDisconnect(out FfiReplicationBridgeDisconnectLease lease);
    uint CompleteDisconnect(ulong requestId, bool accepted);
    uint PushInbound(ulong peer, ReadOnlySpan<byte> payload);
    uint OutboundNextLength(out int length);
    uint LeaseOutbound(byte[] payload, int capacity, out FfiReplicationBridgeLease lease);
    uint CompleteOutbound(ulong leaseId, bool accepted);
}
