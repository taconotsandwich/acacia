using System.Buffers.Binary;
using System.Collections.Generic;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Networking;

internal sealed partial class ManagedWebSocketNetBackend
{
    private bool AddPeer(Peer peer)
    {
        lock (_lock)
        {
            if (!IsGenerationActiveLocked(peer.Generation)
                || _peers.Count + _reservedPeerAdmissions >= MaxPeerCount)
                return false;
            if (_events.Count + _reservedConnectedEvents >= MaxEventCount)
            {
                _droppedEventCount++;
                return false;
            }
            _peers[peer.Id] = peer;
            _events.Enqueue(CreateEvent(kind: 0, peer.Id, hasConn: true, DisconnectReason.ClosedByPeer));
            return true;
        }
    }

    private bool TryReservePeerAdmission(long generation)
    {
        lock (_lock)
        {
            if (!IsGenerationActiveLocked(generation)
                || _peers.Count + _reservedPeerAdmissions >= MaxPeerCount
                || _events.Count + _reservedConnectedEvents >= MaxEventCount)
            {
                return false;
            }
            _reservedPeerAdmissions++;
            _reservedConnectedEvents++;
            return true;
        }
    }

    private bool CommitPeerAdmission(Peer peer)
    {
        lock (_lock)
        {
            if (!IsGenerationActiveLocked(peer.Generation))
                return false;
            _reservedPeerAdmissions--;
            _reservedConnectedEvents--;
            _peers[peer.Id] = peer;
            _events.Enqueue(CreateEvent(kind: 0, peer.Id, hasConn: true, DisconnectReason.ClosedByPeer));
            return true;
        }
    }

    private void ReleasePeerAdmission(long generation)
    {
        lock (_lock)
        {
            if (_generation != generation)
                return;
            _reservedPeerAdmissions--;
            _reservedConnectedEvents--;
        }
    }

    private void RemovePeer(Peer peer, DisconnectReason reason)
    {
        _ = TryTerminatePeer(
            peer,
            reason,
            errorDetail: null,
            requireNonLocalOwner: false,
            abortSocket: false);
    }

    internal bool TryQueueEvent(
        byte kind,
        ClientId conn,
        bool hasConn,
        DisconnectReason reason,
        string detail = "")
    {
        lock (_lock)
            return TryQueueEventLocked(CreateEvent(kind, conn, hasConn, reason, detail));
    }

    private bool TryQueueEventForGeneration(
        byte kind,
        ClientId conn,
        bool hasConn,
        DisconnectReason reason,
        string detail,
        long generation)
    {
        lock (_lock)
        {
            return IsGenerationActiveLocked(generation)
                && TryQueueEventLocked(CreateEvent(kind, conn, hasConn, reason, detail));
        }
    }

    private bool TryTerminatePeer(
        Peer peer,
        DisconnectReason reason,
        string? errorDetail,
        bool requireNonLocalOwner,
        bool abortSocket)
    {
        bool removed;
        bool localDisconnect;
        lock (_lock)
        {
            localDisconnect = peer.IsLocalDisconnectStarted;
            removed = IsGenerationActiveLocked(peer.Generation)
                && _peers.TryGetValue(peer.Id, out Peer? current)
                && ReferenceEquals(current, peer)
                && (!requireNonLocalOwner || !localDisconnect)
                && _peers.Remove(peer.Id);
            if (removed)
            {
                if (errorDetail is not null && !localDisconnect)
                {
                    _ = TryQueueEventLocked(CreateEvent(
                        kind: 2,
                        peer.Id,
                        hasConn: true,
                        DisconnectReason.Error,
                        errorDetail));
                }
                RemovePeerIncomingLocked(peer.Id);
                _ = TryQueueEventLocked(CreateEvent(kind: 1, peer.Id, hasConn: true, reason));
            }
        }
        if (!removed)
            return false;

        if (abortSocket)
        {
            try
            {
                peer.Socket.Abort();
            }
            catch
            {
            }
        }
        peer.CancelSends();
        peer.MarkRemoved();
        return true;
    }

    private bool TryQueueEventLocked(FfiNetEvent netEvent)
    {
        if (!_acceptQueuedWork)
            return false;
        if (_events.Count + _reservedConnectedEvents >= MaxEventCount)
        {
            _droppedEventCount++;
            return false;
        }
        _events.Enqueue(netEvent);
        return true;
    }

    private static unsafe FfiNetEvent CreateEvent(
        byte kind,
        ClientId conn,
        bool hasConn,
        DisconnectReason reason,
        string detail = "")
    {
        FfiNetEvent netEvent = new()
        {
            Kind = kind,
            HasConn = hasConn ? (byte)1 : (byte)0,
            DisconnectReason = EncodeDisconnect(reason),
            Conn = conn.Raw,
        };
        if (detail.Length == 0)
            return netEvent;

        byte* detailPtr = netEvent.Detail;
        Span<byte> destination = new(detailPtr, 240);
        Encoder encoder = Encoding.UTF8.GetEncoder();
        encoder.Convert(
            detail.AsSpan(),
            destination,
            flush: true,
            out _,
            out int bytesUsed,
            out bool completed);
        netEvent.DetailLen = (ushort)bytesUsed;
        netEvent.DetailTruncated = completed ? (byte)0 : (byte)1;
        return netEvent;
    }

    private IncomingEnqueueResult TryEnqueueIncoming(
        Peer peer,
        ulong typeId,
        ManagedIncoming incoming)
    {
        lock (_lock)
        {
            if (!IsGenerationActiveLocked(peer.Generation)
                || !_peers.TryGetValue(peer.Id, out Peer? current)
                || !ReferenceEquals(current, peer)
                || peer.IsLocalDisconnectStarted)
                return IncomingEnqueueResult.StalePeer;
            return TryEnqueueIncomingLocked(typeId, incoming);
        }
    }

    internal bool TryEnqueueIncoming(
        ulong typeId,
        ClientId from,
        ChannelKind channel,
        ReadOnlySpan<byte> payload)
    {
        lock (_lock)
        {
            if (!_acceptQueuedWork)
                return false;
            return TryEnqueueIncomingLocked(
                    typeId,
                    new ManagedIncoming(from, channel, payload.ToArray()))
                == IncomingEnqueueResult.Accepted;
        }
    }

    private IncomingEnqueueResult TryEnqueueIncomingLocked(
        ulong typeId,
        ManagedIncoming incoming)
    {
        if (!_inboxes.TryGetValue(typeId, out Queue<ManagedIncoming>? queue))
            return IncomingEnqueueResult.Accepted;
        if (incoming.Payload.Length > MaxInboxPayloadBytes)
            return IncomingEnqueueResult.PeerCapacity;

        _inboxUsageByPeer.TryGetValue(incoming.From, out PeerInboxUsage peerUsage);
        if (peerUsage.MessageCount >= MaxInboxMessageCountPerPeer
            || incoming.Payload.Length
                > MaxInboxPayloadBytesPerPeer - peerUsage.PayloadBytes)
        {
            return IncomingEnqueueResult.PeerCapacity;
        }
        if (_inboxMessageCount >= MaxInboxMessageCount
            || incoming.Payload.Length
                > MaxInboxQueuedPayloadBytes - _inboxPayloadBytes)
        {
            return IncomingEnqueueResult.GlobalCapacity;
        }
        queue.Enqueue(incoming);
        _inboxMessageCount++;
        _inboxPayloadBytes += incoming.Payload.Length;
        _inboxUsageByPeer[incoming.From] = new PeerInboxUsage(
            peerUsage.MessageCount + 1,
            peerUsage.PayloadBytes + incoming.Payload.Length);
        return IncomingEnqueueResult.Accepted;
    }

    private void ReleasePeerInboxUsageLocked(ManagedIncoming incoming)
    {
        PeerInboxUsage usage = _inboxUsageByPeer[incoming.From];
        int messageCount = usage.MessageCount - 1;
        int payloadBytes = usage.PayloadBytes - incoming.Payload.Length;
        if (messageCount == 0)
        {
            _inboxUsageByPeer.Remove(incoming.From);
            return;
        }
        _inboxUsageByPeer[incoming.From] = new PeerInboxUsage(messageCount, payloadBytes);
    }

    private void RemovePeerIncomingLocked(ClientId peer)
    {
        if (!_inboxUsageByPeer.Remove(peer, out PeerInboxUsage usage))
            return;
        foreach (Queue<ManagedIncoming> queue in _inboxes.Values)
        {
            int count = queue.Count;
            for (int index = 0; index < count; index++)
            {
                ManagedIncoming incoming = queue.Dequeue();
                if (incoming.From != peer)
                    queue.Enqueue(incoming);
            }
        }
        _inboxMessageCount -= usage.MessageCount;
        _inboxPayloadBytes -= usage.PayloadBytes;
    }

    internal int PendingEventCount
    {
        get
        {
            lock (_lock)
                return _events.Count;
        }
    }

    internal int PendingInboxMessageCount
    {
        get
        {
            lock (_lock)
                return _inboxMessageCount;
        }
    }

    internal int PendingInboxPayloadBytes
    {
        get
        {
            lock (_lock)
                return _inboxPayloadBytes;
        }
    }

    internal int PendingOutboundSendCount => _budget.OutboundCount;

    internal int PendingOutboundFrameBytes => _budget.OutboundBytes;

    internal int InProgressFragmentedReceiveBytes => _budget.FragmentedReceiveBytes;

    internal void AttachPeerForTesting(ClientId id, WebSocket socket)
    {
        ArgumentNullException.ThrowIfNull(socket);
        lock (_lock)
        {
            if (_cts is null)
            {
                _generation++;
                _acceptQueuedWork = true;
                _cts = new CancellationTokenSource();
            }
            if (!id.IsValid || _peers.ContainsKey(id))
                throw new ArgumentException("Test peer id must be unique and valid.", nameof(id));
            _peers.Add(id, new Peer(id, socket, _generation, _cts.Token, identity: null));
        }
    }

    private async Task DisconnectPeerAsync(Peer peer)
    {
        using var timeout = new CancellationTokenSource(CloseHandshakeTimeoutMilliseconds);
        try
        {
            await CloseSocketAsync(
                peer.Socket,
                WebSocketCloseStatus.NormalClosure,
                "disconnect",
                timeout.Token).ConfigureAwait(false);
            await peer.Removed.WaitAsync(timeout.Token).ConfigureAwait(false);
            return;
        }
        catch (OperationCanceledException) when (timeout.IsCancellationRequested)
        {
        }
        catch
        {
        }

        try
        {
            peer.Socket.Abort();
        }
        catch
        {
        }
        RemovePeer(peer, DisconnectReason.ClosedByPeer);
    }

    private static async Task ClosePeerAsync(Peer peer, WebSocketCloseStatus status, string reason)
    {
        peer.CancelSends();
        using var timeout = new CancellationTokenSource(CloseHandshakeTimeoutMilliseconds);
        await CloseSocketAsync(peer.Socket, status, reason, timeout.Token).ConfigureAwait(false);
    }

}
