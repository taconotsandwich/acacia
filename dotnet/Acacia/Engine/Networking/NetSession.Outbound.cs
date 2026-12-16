// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

using System.Buffers;
using System.Runtime.CompilerServices;

namespace Acacia.Engine.Networking;

public sealed partial class NetSession
{
    private static DisconnectReason DecodeDisconnect(byte raw) =>
        raw switch
        {
            0 => DisconnectReason.ClosedByPeer, // LocalClose
            1 => DisconnectReason.ClosedByPeer, // RemoteClose
            2 => DisconnectReason.Lost,
            3 => DisconnectReason.AuthRejected,
            _ => DisconnectReason.Error,
        };

    private void SendBytesToServer(ulong typeId, ChannelKind channel, byte[] payload, int len)
    {
        ConnectionId target;
        bool localHost;
        lock (_stateLock)
        {
            target = _serverConnection;
            localHost = _isHost;
        }
        if (localHost)
        {
            QueueLocalDelivery(typeId, payload.AsSpan(0, len));
            return;
        }
        if (!target.IsValid)
        {
            throw new InvalidOperationException(
                $"Network.Send(SendTarget.Server) failed: no active server connection."
            );
        }
        SendBytesUnit(target, typeId, channel, payload, len);
    }

    private void SendBytesUnit(ConnectionId target, ulong typeId, ChannelKind channel, byte[] payload, int len)
    {
        if (!target.IsValid && IsHost)
        {
            QueueLocalDelivery(typeId, payload.AsSpan(0, len));
            return;
        }
        _backend.SendBytes(target, typeId, channel, payload.AsSpan(0, len));
    }

    private void BroadcastBytes(ulong typeId, ChannelKind channel, byte[] payload, int len)
    {
        ReadOnlySpan<byte> encoded = payload.AsSpan(0, len);
        _backend.BroadcastBytes(typeId, channel, encoded);
        if (IsHost)
            QueueLocalDelivery(typeId, encoded);
    }

    private void QueueLocalDelivery(ulong typeId, ReadOnlySpan<byte> payload)
    {
        if (payload.Length > MaxLocalDeliveryBytes)
            throw new NetException(
                "Local network payload exceeds the application payload limit.",
                NetError.FrameTooLarge
            );

        byte[] owned = payload.ToArray();
        lock (_localDeliveryLock)
        {
            if (
                _localDeliveries.Count >= MaxLocalDeliveryCount
                || owned.Length > MaxLocalDeliveryBytes - _localDeliveryBytes
            )
            {
                throw new NetException("Host-local network delivery queue is full.", NetError.Backpressure);
            }
            _localDeliveries.Enqueue(new LocalIncoming(typeId, owned));
            _localDeliveryBytes += owned.Length;
        }
    }

    private void DrainLocalDeliveries()
    {
        LocalIncoming[] pending;
        lock (_localDeliveryLock)
        {
            if (_localDeliveries.Count == 0)
                return;
            pending = _localDeliveries.ToArray();
            _localDeliveries.Clear();
            _localDeliveryBytes = 0;
        }

        foreach (LocalIncoming incoming in pending)
            DispatchLocal(incoming.TypeId, incoming.Payload);
    }

    private void DispatchLocal(ulong typeId, ReadOnlySpan<byte> payload)
    {
        RawInbox? inbox;
        lock (_inboxes)
            _inboxes.TryGetValue(typeId, out inbox);
        inbox?.DispatchLocal(payload);
    }

    private void ClearLocalDeliveries()
    {
        lock (_localDeliveryLock)
        {
            _localDeliveries.Clear();
            _localDeliveryBytes = 0;
        }
    }

    internal int PendingLocalDeliveryCount
    {
        get
        {
            lock (_localDeliveryLock)
                return _localDeliveries.Count;
        }
    }

    private void EnsureSendRegistered(ulong typeId, ChannelKind channel)
    {
        lock (_registeredSendTypes)
        {
            if (_registeredSendTypes.TryGetValue(typeId, out ChannelKind existing))
            {
                if (existing != channel)
                    throw new NetException(
                        "Network message type is already registered with a different channel.",
                        NetError.Conflict
                    );
                return;
            }

            _backend.RegisterSend(typeId, channel);
            _registeredSendTypes[typeId] = channel;
        }
    }

    private void UseBackend(NetworkTransportKind transport, bool authority = false)
    {
        if (transport == NetworkTransportKind.Unspecified)
            throw new ArgumentException("Network transport must be explicit.", nameof(transport));
        if (
            (transport == NetworkTransportKind.Quic || authority)
            && !_allowsNativeQuic
            && _backend is ManagedWebSocketNetBackend
        )
        {
            throw new InvalidOperationException(
                "Native networking belongs to the engine world's default session. Use Network.* in a game or "
                    + "NetSession.CreateStandalone() in an isolated harness."
            );
        }
#if ACACIA_BROWSER
        if (transport == NetworkTransportKind.Quic)
            throw new PlatformNotSupportedException($"Browser builds do not support {transport} networking.");
#endif
        if (_backend is NativeNetBackend native && (authority || transport == NetworkTransportKind.Quic))
        {
            native.Kind = transport;
            return;
        }
        if (
            _backend.Kind == transport
            && (!authority || _backend is not ManagedWebSocketNetBackend)
            && (_backend is not NativeNetBackend || authority || transport == NetworkTransportKind.Quic)
        )
            return;

        lock (_stateLock)
        {
            if (_isServer || _isClient || _connections.Count != 0)
                throw new InvalidOperationException("Cannot change network transport while a session is active.");
        }
        if (_standaloneHandle != 0)
            throw new InvalidOperationException("Standalone native network sessions cannot change transport.");

        _backend.Dispose();
        _backend = transport switch
        {
            NetworkTransportKind.Quic => new NativeNetBackend(),
            NetworkTransportKind.MultipleListeners when authority => new NativeNetBackend { Kind = transport },
            NetworkTransportKind.WebSocket => authority
                ? new NativeNetBackend { Kind = transport }
                : new ManagedWebSocketNetBackend(),
            _ => throw new NotSupportedException($"Network transport {transport} is not supported."),
        };
        RebindBackendRegistrations();
    }

    private void RebindBackendRegistrations()
    {
        lock (_registeredSendTypes)
        {
            foreach (KeyValuePair<ulong, ChannelKind> entry in _registeredSendTypes)
                _backend.RegisterSend(entry.Key, entry.Value);
        }

        lock (_inboxes)
        {
            foreach (RawInbox inbox in _inboxes.Values)
                _backend.RegisterRecv(inbox.TypeId, inbox.Channel);
        }

        if (DrivesEcsIrBridge && _ecsIrMessageTypeId != 0)
            _backend.RegisterRecv(_ecsIrMessageTypeId, ChannelKind.ReliableOrdered);
    }

    private bool DrivesEcsIrBridge =>
        _ecsIrBridge is not null
        && _backend is not NativeNetBackend
        && IsRuntimeWorldBridgeOwner(_allowsNativeQuic, _standaloneHandle);

    internal static bool IsRuntimeWorldBridgeOwner(bool allowsNativeQuic, ulong standaloneHandle) =>
        allowsNativeQuic && standaloneHandle == 0;

    internal bool IsEcsIrBridgeActive => _ecsIrRole != EcsIrBridgeRole.Offline;

    private void PrepareEcsIrTransport()
    {
        if (DrivesEcsIrBridge)
            BindEcsIrTransport();
    }

    private void ActivateEcsIrBridge(EcsIrBridgeRole role)
    {
        if (!DrivesEcsIrBridge)
            return;

        _pendingEcsIrRole = role;
        TryActivatePendingEcsIrBridge();
    }

    private void TryActivatePendingEcsIrBridge()
    {
        if (!DrivesEcsIrBridge || !_pendingEcsIrRole.HasValue || !_ecsIrBridge!.IsWorldAvailable)
        {
            return;
        }

        BindEcsIrTransport();
        EcsIrBridgeRole role = _pendingEcsIrRole.Value;
        uint status = _ecsIrBridge.SetSession(role);
        NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_set_session");
        _ecsIrRole = role;
        _ecsIrDeactivationPending = false;
        _pendingEcsIrRole = null;

        ConnectionId[] established;
        lock (_stateLock)
        {
            established = new ConnectionId[_connections.Count];
            _connections.CopyTo(established);
        }
        foreach (ConnectionId peer in established)
            NotifyEcsIrPeerConnected(peer);
    }

    private void DeactivateEcsIrBridge(bool abandonIfWorldUnavailable = false)
    {
        ClearPendingEcsIrInbound();
        _pendingEcsIrRole = null;
        if (!DrivesEcsIrBridge || _ecsIrRole == EcsIrBridgeRole.Offline)
        {
            _ecsIrDeactivationPending = false;
            return;
        }

        _ecsIrDeactivationPending = true;
        uint status = _ecsIrBridge!.SetSession(EcsIrBridgeRole.Offline);
        if (abandonIfWorldUnavailable && status == (uint)NetError.WorldUnavailable)
        {
            NetStatus.ConsumeAndIgnoreLastError();
            _ecsIrRole = EcsIrBridgeRole.Offline;
            _ecsIrDeactivationPending = false;
            return;
        }
        NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_set_session");
        _ecsIrRole = EcsIrBridgeRole.Offline;
        _ecsIrDeactivationPending = false;
    }

    private void BindEcsIrTransport()
    {
        if (_ecsIrMessageTypeId == 0)
        {
            _ecsIrMessageTypeId = _ecsIrBridge!.MessageTypeId;
            if (_ecsIrMessageTypeId == 0)
            {
                throw new BadImageFormatException("The ECS IR replication message type id must be non-zero.");
            }
            _ecsIrInbox = new RawInbox(this, _ecsIrMessageTypeId, ChannelKind.ReliableOrdered);
        }

        EnsureSendRegistered(_ecsIrMessageTypeId, ChannelKind.ReliableOrdered);
        _backend.RegisterRecv(_ecsIrMessageTypeId, ChannelKind.ReliableOrdered);
    }

    private void NotifyEcsIrPeerConnected(ConnectionId peer)
    {
        if (!DrivesEcsIrBridge || _ecsIrRole == EcsIrBridgeRole.Offline || !peer.IsValid)
        {
            return;
        }
        uint status = _ecsIrBridge!.PeerConnected(
            peer.Raw,
            _ecsIrRole == EcsIrBridgeRole.Client ? LocalClientId.Raw : 0
        );
        NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_peer_connected");
    }

    private void NotifyEcsIrPeerDisconnected(ConnectionId peer)
    {
        if (!DrivesEcsIrBridge || _ecsIrRole == EcsIrBridgeRole.Offline || !peer.IsValid)
        {
            return;
        }
        uint status = _ecsIrBridge!.PeerDisconnected(peer.Raw);
        NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_peer_disconnected");
    }

    private uint PushEcsIrInbound(ConnectionId peer, ReadOnlySpan<byte> payload)
    {
        if (!DrivesEcsIrBridge || _ecsIrRole == EcsIrBridgeRole.Offline)
            return (uint)NetError.NotConnected;
        if (!peer.IsValid)
            return (uint)NetError.NotConnected;
        return _ecsIrBridge!.PushInbound(peer.Raw, payload);
    }

    private void DrainEcsIrInbound()
    {
        if (_ecsIrInbox is null || !DrivesEcsIrBridge || _ecsIrRole == EcsIrBridgeRole.Offline)
        {
            return;
        }

        if (_pendingEcsIrInbound is not null)
        {
            uint pendingStatus = PushEcsIrInbound(
                _pendingEcsIrInbound.Peer,
                _pendingEcsIrInbound.Payload.AsSpan(0, _pendingEcsIrInbound.Length)
            );
            if (IsEcsIrIngressBackpressure(pendingStatus))
                return;
            PendingEcsIrInbound pending = _pendingEcsIrInbound;
            _pendingEcsIrInbound = null;
            ArrayPool<byte>.Shared.Return(pending.Payload);
            if (pendingStatus != (uint)NetError.None && pendingStatus != (uint)NetError.NotConnected)
            {
                NetStatus.ThrowIfError(pendingStatus, "acacia_net_ecs_ir_push_inbound");
            }
        }

        for (int record = 0; record < MaxEcsIrOutboundBatchesPerPump; record++)
        {
            if (!_ecsIrInbox.TryDrainOne(out ConnectionId peer, out byte[]? payload, out int length))
                return;
            if (payload is null)
                throw new BadImageFormatException("The ECS IR inbox returned a null payload.");

            uint status;
            try
            {
                status = PushEcsIrInbound(peer, payload.AsSpan(0, length));
            }
            catch
            {
                ArrayPool<byte>.Shared.Return(payload);
                throw;
            }
            if (IsEcsIrIngressBackpressure(status))
            {
                _pendingEcsIrInbound = new PendingEcsIrInbound(peer, payload, length);
                return;
            }
            ArrayPool<byte>.Shared.Return(payload);
            if (status != (uint)NetError.None && status != (uint)NetError.NotConnected)
                NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_push_inbound");
        }
    }

    private static bool IsEcsIrIngressBackpressure(uint status) =>
        status == (uint)NetError.Backpressure || status == (uint)NetError.WorldUnavailable;

    private void ClearPendingEcsIrInbound()
    {
        PendingEcsIrInbound? pending = _pendingEcsIrInbound;
        _pendingEcsIrInbound = null;
        if (pending is not null)
            ArrayPool<byte>.Shared.Return(pending.Payload);
    }

    private void PumpEcsIrOutbound()
    {
        if (!DrivesEcsIrBridge || _ecsIrRole == EcsIrBridgeRole.Offline)
            return;

        DrainEcsIrDisconnectRequests();

        for (int batch = 0; batch < MaxEcsIrOutboundBatchesPerPump; batch++)
        {
            uint nextStatus = _ecsIrBridge!.OutboundNextLength(out int payloadLength);
            NetStatus.ThrowIfError(nextStatus, "acacia_net_ecs_ir_outbound_next_len");
            if (payloadLength == -1)
                return;
            if (payloadLength < 0 || payloadLength > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            {
                throw new BadImageFormatException(
                    "The ECS IR replication bridge returned an invalid outbound payload length."
                );
            }

            byte[] payload = ArrayPool<byte>.Shared.Rent(Math.Max(1, payloadLength));
            try
            {
                uint leaseStatus = _ecsIrBridge.LeaseOutbound(
                    payload,
                    payloadLength,
                    out FfiReplicationBridgeLease lease
                );
                NetStatus.ThrowIfError(leaseStatus, "acacia_net_ecs_ir_outbound_lease");
                if (lease.LeaseId == 0 || lease.PayloadLen != payloadLength || lease.Reserved != 0)
                {
                    if (lease.LeaseId != 0)
                        CompleteEcsIrOutbound(lease.LeaseId, accepted: false);
                    throw new BadImageFormatException(
                        "The ECS IR replication bridge returned an invalid outbound lease."
                    );
                }

                if (lease.Peer == 0)
                {
                    CompleteEcsIrOutbound(lease.LeaseId, accepted: false);
                    return;
                }

                uint sendStatus;
                try
                {
                    sendStatus = SendRaw(
                        new ConnectionId(lease.Peer),
                        _ecsIrMessageTypeId,
                        ChannelKind.ReliableOrdered,
                        payload.AsSpan(0, payloadLength)
                    );
                }
                catch
                {
                    CompleteEcsIrOutbound(lease.LeaseId, accepted: false);
                    throw;
                }

                CompleteEcsIrOutbound(lease.LeaseId, sendStatus == (uint)NetError.None);
                if (sendStatus != (uint)NetError.None)
                    return;
            }
            finally
            {
                ArrayPool<byte>.Shared.Return(payload);
            }
        }
    }

    private void DrainEcsIrDisconnectRequests()
    {
        for (int request = 0; request < MaxEcsIrOutboundBatchesPerPump; request++)
        {
            uint status = _ecsIrBridge!.LeaseDisconnect(out FfiReplicationBridgeDisconnectLease lease);
            NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_disconnect_lease");
            if (lease.RequestId == 0 && lease.Peer == 0)
                return;
            if (lease.RequestId == 0 || lease.Peer == 0)
            {
                if (lease.RequestId != 0)
                    CompleteEcsIrDisconnect(lease.RequestId, accepted: false);
                throw new BadImageFormatException(
                    "The ECS IR replication bridge returned an invalid disconnect lease."
                );
            }

            try
            {
                _backend.Disconnect(new ConnectionId(lease.Peer));
            }
            catch (NetException exception) when (exception.Error == NetError.NotConnected)
            {
                CompleteEcsIrDisconnect(lease.RequestId, accepted: true);
                continue;
            }
            catch (NetException exception) when (exception.Error == NetError.Backpressure)
            {
                CompleteEcsIrDisconnect(lease.RequestId, accepted: false);
                return;
            }
            catch
            {
                CompleteEcsIrDisconnect(lease.RequestId, accepted: false);
                throw;
            }

            CompleteEcsIrDisconnect(lease.RequestId, accepted: true);
        }
    }

    private void CompleteEcsIrDisconnect(ulong requestId, bool accepted)
    {
        uint status = _ecsIrBridge!.CompleteDisconnect(requestId, accepted);
        NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_disconnect_complete");
    }

    private void CompleteEcsIrOutbound(ulong leaseId, bool accepted)
    {
        uint status = _ecsIrBridge!.CompleteOutbound(leaseId, accepted);
        NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_outbound_complete");
    }

    public uint SendRaw(ConnectionId targetClient, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        ThrowIfDisposed();
        if (!TryEnterNetworkOperation(out NetworkOperationAdmission admission))
            return (uint)NetError.NotConnected;
        using (admission)
        {
            try
            {
                EnsureSendRegistered(typeId, channel);
                if (!targetClient.IsValid && IsHost)
                    QueueLocalDelivery(typeId, payload);
                else
                    _backend.SendBytes(targetClient, typeId, channel, payload);
                return (uint)NetError.None;
            }
            catch (NetException ex)
            {
                return (uint)ex.Error;
            }
        }
    }

    public uint BroadcastRaw(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        ThrowIfDisposed();
        if (!TryEnterNetworkOperation(out NetworkOperationAdmission admission))
            return (uint)NetError.NotConnected;
        using (admission)
        {
            try
            {
                EnsureSendRegistered(typeId, channel);
                _backend.BroadcastBytes(typeId, channel, payload);
                if (IsHost)
                    QueueLocalDelivery(typeId, payload);
                return (uint)NetError.None;
            }
            catch (NetException ex)
            {
                return (uint)ex.Error;
            }
        }
    }

    public uint SendRpcRaw(ulong typeId, byte targetKind, ulong targetConn, ReadOnlySpan<byte> payload)
    {
        ThrowIfDisposed();
        if (!TryEnterNetworkOperation(out NetworkOperationAdmission admission))
            return (uint)NetError.NotConnected;
        using (admission)
        {
            try
            {
                bool isHost;
                bool isClient;
                ConnectionId serverConnection;
                lock (_stateLock)
                {
                    isHost = _isHost;
                    isClient = _isClient;
                    serverConnection = _serverConnection;
                }

                switch (targetKind)
                {
                    case 0: // FFI Single; also the generated ServerRpc route.
                        if (targetConn == 0)
                        {
                            if (isHost)
                            {
                                QueueLocalDelivery(typeId, payload);
                                return (uint)NetError.None;
                            }
                            if (isClient && serverConnection.IsValid)
                                targetConn = serverConnection.Raw;
                        }
                        return _backend.RpcSend(typeId, targetKind, targetConn, payload);
                    case 1: // FFI All.
                        uint status = _backend.RpcSend(typeId, targetKind, targetConn, payload);
                        if (status == 0 && isHost)
                            QueueLocalDelivery(typeId, payload);
                        return status;
                    default:
                        return 4; // FFI InvalidArgument.
                }
            }
            catch (NetException ex)
            {
                return (uint)ex.Error;
            }
        }
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(NetSession));
    }
}
