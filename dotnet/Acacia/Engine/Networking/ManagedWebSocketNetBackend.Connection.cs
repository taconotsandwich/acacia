using System.Net.WebSockets;
using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

internal sealed partial class ManagedWebSocketNetBackend
{
    private async Task ConnectClientAsync(
        ClientWebSocket socket,
        Uri uri,
        byte[] credentialSnapshot,
        ConnectionId conn,
        long generation,
        CancellationToken ct
    )
    {
        Peer? peer = null;
        bool peerAdmitted = false;
        Exception? peerFailure = null;
        try
        {
            await socket.ConnectAsync(uri, ct).ConfigureAwait(false);
            byte[] identityFrame;
            using (var authTimeout = CancellationTokenSource.CreateLinkedTokenSource(ct))
            {
                authTimeout.CancelAfter(AuthenticationTimeoutMilliseconds);
                byte[] authFrame = ManagedNetWire.EncodeAuthentication(credentialSnapshot);
                try
                {
                    await socket
                        .SendAsync(authFrame, WebSocketMessageType.Binary, true, authTimeout.Token)
                        .ConfigureAwait(false);
                }
                finally
                {
                    CryptographicOperations.ZeroMemory(authFrame);
                }
                identityFrame = await ReceiveOneBinaryMessageAsync(
                        socket,
                        ManagedNetWire.IdentityFrameSize,
                        authTimeout.Token
                    )
                    .ConfigureAwait(false);
            }
            if (
                !ManagedNetWire.TryDecodeClientIdentityAssignment(identityFrame, out ulong assignedId)
                || !TrySetInitialClientIdentity(generation, assignedId)
            )
            {
                throw new NetworkAuthenticationRejectedException();
            }
            peer = new Peer(conn, socket, generation, ct, identity: null);
            if (!AddPeer(peer))
                throw new NetException("WebSocket peer capacity reached.", new NetError.Backpressure());
            peerAdmitted = true;
            await ReceiveLoopAsync(peer, ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested) { }
        catch (NetworkAuthenticationRejectedException)
        {
            _ = TryQueueEventForGeneration(
                kind: 1,
                conn: conn,
                hasConn: true,
                reason: new DisconnectReason.AuthRejected("authentication rejected"),
                detail: string.Empty,
                generation: generation
            );
        }
        catch (Exception ex)
        {
            if (peerAdmitted && peer is not null)
            {
                peerFailure = ex;
            }
            else
            {
                _ = TryQueueEventForGeneration(
                    kind: 2,
                    conn: conn,
                    hasConn: true,
                    reason: null,
                    detail: ex.Message,
                    generation: generation
                );
            }
        }
        finally
        {
            CryptographicOperations.ZeroMemory(credentialSnapshot);
            if (peer != null)
            {
                _ = TryTerminatePeer(
                    peer,
                    peerFailure is null
                        ? new DisconnectReason.RemoteClose()
                        : new DisconnectReason.Lost(peerFailure.Message),
                    peerFailure?.Message,
                    requireNonLocalOwner: false,
                    abortSocket: false
                );
            }
            lock (_lock)
            {
                if (_generation == generation && ReferenceEquals(_clientSocket, socket))
                {
                    _clientSocket = null;
                    _clientTask = null;
                    _client = false;
                }
            }
            socket.Dispose();
        }
    }

    private bool TrySetInitialClientIdentity(long generation, ulong assignedId)
    {
        lock (_lock)
        {
            if (!IsGenerationActiveLocked(generation) || !_client || assignedId == 0 || _authoritativeClientId != 0)
            {
                return false;
            }
            _authoritativeClientId = assignedId;
            return true;
        }
    }

    private async Task ReceiveLoopAsync(Peer peer, CancellationToken ct)
    {
        const int receiveBufferBytes = 4096;
        if (!_budget.TryReserveFragmentedReceive(receiveBufferBytes))
        {
            await ClosePeerAsync(peer, WebSocketCloseStatus.EndpointUnavailable, "receive memory budget exhausted")
                .ConfigureAwait(false);
            return;
        }
        byte[] buffer;
        try
        {
            buffer = new byte[receiveBufferBytes];
        }
        catch
        {
            _budget.ReleaseFragmentedReceive(receiveBufferBytes);
            throw;
        }
        try
        {
            while (!ct.IsCancellationRequested && peer.Socket.State == WebSocketState.Open)
            {
                using var message = new MemoryStream();
                int reservedCapacity = 0;
                try
                {
                    WebSocketReceiveResult result;
                    do
                    {
                        result = await peer.Socket.ReceiveAsync(buffer, ct).ConfigureAwait(false);
                        if (result.MessageType == WebSocketMessageType.Close)
                            return;
                        int maximumFrameBytes =
                            NetworkPayloadLimits.MaxApplicationPayloadBytes + ManagedNetWire.HeaderSize;
                        if (message.Length > maximumFrameBytes - result.Count)
                        {
                            await ClosePeerAsync(peer, WebSocketCloseStatus.MessageTooBig, "frame exceeds limit")
                                .ConfigureAwait(false);
                            return;
                        }
                        if (!TryGrowReceiveBuffer(message, result.Count, maximumFrameBytes, ref reservedCapacity))
                        {
                            await ClosePeerAsync(
                                    peer,
                                    WebSocketCloseStatus.EndpointUnavailable,
                                    "receive memory budget exhausted"
                                )
                                .ConfigureAwait(false);
                            return;
                        }
                        message.Write(buffer, 0, result.Count);
                    } while (!result.EndOfMessage);

                    if (result.MessageType != WebSocketMessageType.Binary)
                    {
                        await ClosePeerAsync(peer, WebSocketCloseStatus.PolicyViolation, "binary frames required")
                            .ConfigureAwait(false);
                        return;
                    }
                    byte[] frame = message.GetBuffer();
                    int frameLength = checked((int)message.Length);
                    if (ManagedNetWire.HasReservedControlMetadata(frame.AsSpan(0, frameLength)))
                    {
                        if (
                            !ManagedNetWire.TryDecodeClientIdentityAssignment(
                                frame.AsSpan(0, frameLength),
                                out ulong assignedId
                            ) || !TryApplyClientIdentityAssignment(peer, assignedId)
                        )
                        {
                            await ClosePeerAsync(
                                    peer,
                                    WebSocketCloseStatus.PolicyViolation,
                                    "invalid identity assignment"
                                )
                                .ConfigureAwait(false);
                            return;
                        }
                        continue;
                    }
                    if (
                        !ManagedNetWire.TryDecode(
                            frame.AsSpan(0, frameLength),
                            out ulong typeId,
                            out ChannelKind channel,
                            out byte[] payload
                        )
                    )
                    {
                        await ClosePeerAsync(peer, WebSocketCloseStatus.PolicyViolation, "invalid network frame")
                            .ConfigureAwait(false);
                        return;
                    }
                    IncomingEnqueueResult enqueue = TryEnqueueIncoming(
                        peer,
                        typeId,
                        new ManagedIncoming(peer.Id, channel, payload)
                    );
                    if (enqueue == IncomingEnqueueResult.StalePeer)
                        return;
                    if (enqueue != IncomingEnqueueResult.Accepted)
                    {
                        string reason =
                            enqueue == IncomingEnqueueResult.PeerCapacity
                                ? "peer inbound queue is full"
                                : "inbound queue is full";
                        await ClosePeerAsync(peer, WebSocketCloseStatus.PolicyViolation, reason).ConfigureAwait(false);
                        return;
                    }
                }
                finally
                {
                    _budget.ReleaseFragmentedReceive(reservedCapacity);
                }
            }
        }
        finally
        {
            _budget.ReleaseFragmentedReceive(receiveBufferBytes);
        }
    }

    private bool TryApplyClientIdentityAssignment(Peer peer, ulong assignedId)
    {
        lock (_lock)
        {
            if (
                !IsGenerationActiveLocked(peer.Generation)
                || !_peers.TryGetValue(peer.Id, out Peer? current)
                || !ReferenceEquals(current, peer)
                || !_client
                || peer.Id.Raw != ServerConnectionId
                || assignedId == 0
            )
                return false;
            if (_authoritativeClientId == 0)
            {
                _authoritativeClientId = assignedId;
                return true;
            }
            return _authoritativeClientId == assignedId;
        }
    }
}
