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

        if (DrivesReplicationBridge && _replicationMessageTypeId != 0)
            _backend.RegisterRecv(_replicationMessageTypeId, ChannelKind.ReliableOrdered);
    }

    private bool DrivesReplicationBridge =>
        _replicationBridge is not null
        && _backend is not NativeNetBackend
        && IsRuntimeWorldBridgeOwner(_allowsNativeQuic, _standaloneHandle);

    internal static bool IsRuntimeWorldBridgeOwner(bool allowsNativeQuic, ulong standaloneHandle) =>
        allowsNativeQuic && standaloneHandle == 0;

    internal bool IsReplicationBridgeActive => _replicationRole != ReplicationBridgeRole.Offline;

    private void PrepareReplicationTransport()
    {
        if (DrivesReplicationBridge)
            BindReplicationTransport();
    }

    private void ActivateReplicationBridge(ReplicationBridgeRole role)
    {
        if (!DrivesReplicationBridge)
            return;

        _pendingReplicationRole = role;
        TryActivatePendingReplicationBridge();
    }

    private void TryActivatePendingReplicationBridge()
    {
        if (!DrivesReplicationBridge || !_pendingReplicationRole.HasValue || !_replicationBridge!.IsWorldAvailable)
        {
            return;
        }

        BindReplicationTransport();
        ReplicationBridgeRole role = _pendingReplicationRole.Value;
        uint status = _replicationBridge.SetSession(role);
        NetStatus.ThrowIfError(status, "acacia_net_replication_set_session");
        _replicationRole = role;
        _replicationDeactivationPending = false;
        _pendingReplicationRole = null;

        ConnectionId[] established;
        lock (_stateLock)
        {
            established = new ConnectionId[_connections.Count];
            _connections.CopyTo(established);
        }
        foreach (ConnectionId peer in established)
            NotifyReplicationPeerConnected(peer);
    }

    private void DeactivateReplicationBridge(bool abandonIfWorldUnavailable = false)
    {
        ClearPendingReplicationInbound();
        _pendingReplicationRole = null;
        if (!DrivesReplicationBridge || _replicationRole == ReplicationBridgeRole.Offline)
        {
            _replicationDeactivationPending = false;
            return;
        }

        _replicationDeactivationPending = true;
        uint status = _replicationBridge!.SetSession(ReplicationBridgeRole.Offline);
        if (abandonIfWorldUnavailable && status == (uint)NetError.WorldUnavailable)
        {
            NetStatus.ConsumeAndIgnoreLastError();
            _replicationRole = ReplicationBridgeRole.Offline;
            _replicationDeactivationPending = false;
            return;
        }
        NetStatus.ThrowIfError(status, "acacia_net_replication_set_session");
        _replicationRole = ReplicationBridgeRole.Offline;
        _replicationDeactivationPending = false;
    }

    private void BindReplicationTransport()
    {
        if (_replicationMessageTypeId == 0)
        {
            _replicationMessageTypeId = _replicationBridge!.MessageTypeId;
            if (_replicationMessageTypeId == 0)
            {
                throw new BadImageFormatException("The replication message type id must be non-zero.");
            }
            _replicationInbox = new RawInbox(this, _replicationMessageTypeId, ChannelKind.ReliableOrdered);
        }

        EnsureSendRegistered(_replicationMessageTypeId, ChannelKind.ReliableOrdered);
        _backend.RegisterRecv(_replicationMessageTypeId, ChannelKind.ReliableOrdered);
    }

    private void NotifyReplicationPeerConnected(ConnectionId peer)
    {
        if (!DrivesReplicationBridge || _replicationRole == ReplicationBridgeRole.Offline || !peer.IsValid)
        {
            return;
        }
        uint status = _replicationBridge!.PeerConnected(
            peer.Raw,
            _replicationRole == ReplicationBridgeRole.Client ? LocalClientId.Raw : 0
        );
        NetStatus.ThrowIfError(status, "acacia_net_replication_peer_connected");
    }

    private void NotifyReplicationPeerDisconnected(ConnectionId peer)
    {
        if (!DrivesReplicationBridge || _replicationRole == ReplicationBridgeRole.Offline || !peer.IsValid)
        {
            return;
        }
        uint status = _replicationBridge!.PeerDisconnected(peer.Raw);
        NetStatus.ThrowIfError(status, "acacia_net_replication_peer_disconnected");
    }

    private uint PushReplicationInbound(ConnectionId peer, ReadOnlySpan<byte> payload)
    {
        if (!DrivesReplicationBridge || _replicationRole == ReplicationBridgeRole.Offline)
            return (uint)NetError.NotConnected;
        if (!peer.IsValid)
            return (uint)NetError.NotConnected;
        return _replicationBridge!.PushInbound(peer.Raw, payload);
    }

    private void DrainReplicationInbound()
    {
        if (_replicationInbox is null || !DrivesReplicationBridge || _replicationRole == ReplicationBridgeRole.Offline)
        {
            return;
        }

        if (_pendingReplicationInbound is not null)
        {
            uint pendingStatus = PushReplicationInbound(
                _pendingReplicationInbound.Peer,
                _pendingReplicationInbound.Payload.AsSpan(0, _pendingReplicationInbound.Length)
            );
            if (IsReplicationIngressBackpressure(pendingStatus))
                return;
            PendingReplicationInbound pending = _pendingReplicationInbound;
            _pendingReplicationInbound = null;
            ArrayPool<byte>.Shared.Return(pending.Payload);
            if (pendingStatus != (uint)NetError.None && pendingStatus != (uint)NetError.NotConnected)
            {
                NetStatus.ThrowIfError(pendingStatus, "acacia_net_replication_push_inbound");
            }
        }

        for (int record = 0; record < MaxReplicationOutboundBatchesPerPump; record++)
        {
            if (!_replicationInbox.TryDrainOne(out ConnectionId peer, out byte[]? payload, out int length))
                return;
            if (payload is null)
                throw new BadImageFormatException("The replication inbox returned a null payload.");

            uint status;
            try
            {
                status = PushReplicationInbound(peer, payload.AsSpan(0, length));
            }
            catch
            {
                ArrayPool<byte>.Shared.Return(payload);
                throw;
            }
            if (IsReplicationIngressBackpressure(status))
            {
                _pendingReplicationInbound = new PendingReplicationInbound(peer, payload, length);
                return;
            }
            ArrayPool<byte>.Shared.Return(payload);
            if (status != (uint)NetError.None && status != (uint)NetError.NotConnected)
                NetStatus.ThrowIfError(status, "acacia_net_replication_push_inbound");
        }
    }

    private static bool IsReplicationIngressBackpressure(uint status) =>
        status == (uint)NetError.Backpressure || status == (uint)NetError.WorldUnavailable;

    private void ClearPendingReplicationInbound()
    {
        PendingReplicationInbound? pending = _pendingReplicationInbound;
        _pendingReplicationInbound = null;
        if (pending is not null)
            ArrayPool<byte>.Shared.Return(pending.Payload);
    }

    private void PumpReplicationOutbound()
    {
        if (!DrivesReplicationBridge || _replicationRole == ReplicationBridgeRole.Offline)
            return;

        DrainReplicationDisconnectRequests();

        for (int batch = 0; batch < MaxReplicationOutboundBatchesPerPump; batch++)
        {
            uint nextStatus = _replicationBridge!.OutboundNextLength(out int payloadLength);
            NetStatus.ThrowIfError(nextStatus, "acacia_net_replication_outbound_next_len");
            if (payloadLength == -1)
                return;
            if (payloadLength < 0 || payloadLength > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            {
                throw new BadImageFormatException(
                    "The replication bridge returned an invalid outbound payload length."
                );
            }

            byte[] payload = ArrayPool<byte>.Shared.Rent(Math.Max(1, payloadLength));
            try
            {
                uint leaseStatus = _replicationBridge.LeaseOutbound(
                    payload,
                    payloadLength,
                    out FfiReplicationBridgeLease lease
                );
                NetStatus.ThrowIfError(leaseStatus, "acacia_net_replication_outbound_lease");
                if (lease.LeaseId == 0 || lease.PayloadLen != payloadLength || lease.Reserved != 0)
                {
                    if (lease.LeaseId != 0)
                        CompleteReplicationOutbound(lease.LeaseId, accepted: false);
                    throw new BadImageFormatException("The replication bridge returned an invalid outbound lease.");
                }

                if (lease.Peer == 0)
                {
                    CompleteReplicationOutbound(lease.LeaseId, accepted: false);
                    return;
                }

                uint sendStatus;
                try
                {
                    sendStatus = SendRaw(
                        new ConnectionId(lease.Peer),
                        _replicationMessageTypeId,
                        ChannelKind.ReliableOrdered,
                        payload.AsSpan(0, payloadLength)
                    );
                }
                catch
                {
                    CompleteReplicationOutbound(lease.LeaseId, accepted: false);
                    throw;
                }

                CompleteReplicationOutbound(lease.LeaseId, sendStatus == (uint)NetError.None);
                if (sendStatus != (uint)NetError.None)
                    return;
            }
            finally
            {
                ArrayPool<byte>.Shared.Return(payload);
            }
        }
    }

    private void DrainReplicationDisconnectRequests()
    {
        for (int request = 0; request < MaxReplicationOutboundBatchesPerPump; request++)
        {
            uint status = _replicationBridge!.LeaseDisconnect(out FfiReplicationBridgeDisconnectLease lease);
            NetStatus.ThrowIfError(status, "acacia_net_replication_disconnect_lease");
            if (lease.RequestId == 0 && lease.Peer == 0)
                return;
            if (lease.RequestId == 0 || lease.Peer == 0)
            {
                if (lease.RequestId != 0)
                    CompleteReplicationDisconnect(lease.RequestId, accepted: false);
                throw new BadImageFormatException("The replication bridge returned an invalid disconnect lease.");
            }

            try
            {
                _backend.Disconnect(new ConnectionId(lease.Peer));
            }
            catch (NetException exception) when (exception.Error == NetError.NotConnected)
            {
                CompleteReplicationDisconnect(lease.RequestId, accepted: true);
                continue;
            }
            catch (NetException exception) when (exception.Error == NetError.Backpressure)
            {
                CompleteReplicationDisconnect(lease.RequestId, accepted: false);
                return;
            }
            catch
            {
                CompleteReplicationDisconnect(lease.RequestId, accepted: false);
                throw;
            }

            CompleteReplicationDisconnect(lease.RequestId, accepted: true);
        }
    }

    private void CompleteReplicationDisconnect(ulong requestId, bool accepted)
    {
        uint status = _replicationBridge!.CompleteDisconnect(requestId, accepted);
        NetStatus.ThrowIfError(status, "acacia_net_replication_disconnect_complete");
    }

    private void CompleteReplicationOutbound(ulong leaseId, bool accepted)
    {
        uint status = _replicationBridge!.CompleteOutbound(leaseId, accepted);
        NetStatus.ThrowIfError(status, "acacia_net_replication_outbound_complete");
    }

    internal uint SendRaw(ConnectionId targetClient, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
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

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(NetSession));
    }
}
