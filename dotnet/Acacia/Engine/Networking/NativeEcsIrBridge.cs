// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.


namespace Acacia.Engine.Networking;

internal sealed class NativeEcsIrBridge : IEcsIrBridge
{
    internal static readonly NativeEcsIrBridge Instance = new();

    private NativeEcsIrBridge()
    {
    }

    public unsafe bool IsWorldAvailable
    {
        get
        {
            FfiSessionStatus status = default;
            uint result = NativeMethods.acacia_net_session_status((IntPtr)(&status));
            if (result == (uint)NetError.WorldUnavailable)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return false;
            }
            NetStatus.ThrowIfError(result, "acacia_net_session_status");
            return true;
        }
    }

    public ulong MessageTypeId => NativeMethods.acacia_net_ecs_ir_message_type_id();

    public uint SetSession(EcsIrBridgeRole role) =>
        NativeMethods.acacia_net_ecs_ir_set_session((byte)role);

    public uint PeerConnected(ulong peer, ulong localClient) =>
        NativeMethods.acacia_net_ecs_ir_peer_connected(peer, localClient);

    public uint PeerDisconnected(ulong peer) =>
        NativeMethods.acacia_net_ecs_ir_peer_disconnected(peer);

    public unsafe uint LeaseDisconnect(out FfiReplicationBridgeDisconnectLease lease)
    {
        FfiReplicationBridgeDisconnectLease value = default;
        uint status = NativeMethods.acacia_net_ecs_ir_disconnect_lease((IntPtr)(&value));
        lease = value;
        return status;
    }

    public uint CompleteDisconnect(ulong requestId, bool accepted) =>
        NativeMethods.acacia_net_ecs_ir_disconnect_complete(
            requestId,
            accepted ? (byte)1 : (byte)0);

    public unsafe uint PushInbound(ulong peer, ReadOnlySpan<byte> payload)
    {
        fixed (byte* ptr = payload)
        {
            return NativeMethods.acacia_net_ecs_ir_push_inbound(
                peer,
                (IntPtr)ptr,
                payload.Length);
        }
    }

    public unsafe uint OutboundNextLength(out int length)
    {
        int value = -1;
        uint status = NativeMethods.acacia_net_ecs_ir_outbound_next_len((IntPtr)(&value));
        length = value;
        return status;
    }

    public unsafe uint LeaseOutbound(
        byte[] payload,
        int capacity,
        out FfiReplicationBridgeLease lease)
    {
        FfiReplicationBridgeLease value = default;
        fixed (byte* ptr = payload)
        {
            uint status = NativeMethods.acacia_net_ecs_ir_outbound_lease(
                (IntPtr)(&value),
                (IntPtr)ptr,
                capacity);
            lease = value;
            return status;
        }
    }

    public uint CompleteOutbound(ulong leaseId, bool accepted) =>
        NativeMethods.acacia_net_ecs_ir_outbound_complete(
            leaseId,
            accepted ? (byte)1 : (byte)0);
}
