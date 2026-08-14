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
#if !ACACIA_BROWSER
    private async Task AcceptLoopAsync(
        System.Net.HttpListener listener,
        JoinTicketAuthenticator authenticator,
        long generation,
        CancellationToken ct)
    {
        while (!ct.IsCancellationRequested && IsGenerationActive(generation))
        {
            System.Net.HttpListenerContext context;
            try
            {
                context = await listener.GetContextAsync().ConfigureAwait(false);
            }
            catch when (ct.IsCancellationRequested)
            {
                break;
            }
            catch (ObjectDisposedException)
            {
                break;
            }
            catch (System.Net.HttpListenerException) when (!IsGenerationActive(generation))
            {
                break;
            }

            if (!IsGenerationActive(generation))
            {
                context.Response.StatusCode = 503;
                context.Response.Close();
                break;
            }

            if (!context.Request.IsWebSocketRequest)
            {
                context.Response.StatusCode = 426;
                context.Response.Close();
                continue;
            }

            if (!_pendingAuthentication.Wait(0))
            {
                context.Response.StatusCode = 503;
                context.Response.Close();
                continue;
            }
            try
            {
                _ = TrackTask(
                    AcceptPeerAsync(context, authenticator, generation, ct),
                    generation);
            }
            catch
            {
                _pendingAuthentication.Release();
                throw;
            }
        }
    }

    private async Task AcceptPeerAsync(
        System.Net.HttpListenerContext context,
        JoinTicketAuthenticator authenticator,
        long generation,
        CancellationToken ct)
    {
        System.Net.WebSockets.WebSocketContext? wsContext = null;
        try
        {
            wsContext = await context.AcceptWebSocketAsync(subProtocol: null).ConfigureAwait(false);
            if (!IsGenerationActive(generation))
            {
                wsContext.WebSocket.Abort();
                return;
            }

            byte[] frame;
            using (var authTimeout = CancellationTokenSource.CreateLinkedTokenSource(ct))
            {
                authTimeout.CancelAfter(AuthenticationTimeoutMilliseconds);
                frame = await ReceiveOneBinaryMessageAsync(
                    wsContext.WebSocket,
                    ManagedNetWire.HeaderSize + JoinTicketWire.MaxTicketBytes,
                    authTimeout.Token).ConfigureAwait(false);
            }
            if (!ManagedNetWire.TryDecodeAuthentication(frame, out byte[] ticket))
            {
                CryptographicOperations.ZeroMemory(frame);
                await RejectSocketAsync(
                    wsContext.WebSocket,
                    WebSocketCloseStatus.PolicyViolation,
                    "authentication rejected").ConfigureAwait(false);
                return;
            }
            CryptographicOperations.ZeroMemory(frame);
            var id = new ClientId((ulong)Interlocked.Increment(ref _nextServerClientId));
            bool admissionReserved = TryReservePeerAdmission(generation);
            if (!admissionReserved)
            {
                CryptographicOperations.ZeroMemory(ticket);
                await RejectSocketAsync(
                    wsContext.WebSocket,
                    WebSocketCloseStatus.EndpointUnavailable,
                    "server capacity reached").ConfigureAwait(false);
                return;
            }
            bool accepted;
            JoinTicketIdentity? identity;
            try
            {
                accepted = authenticator.TryValidate(ticket, out identity);
            }
            catch
            {
                ReleasePeerAdmission(generation);
                admissionReserved = false;
                throw;
            }
            finally
            {
                CryptographicOperations.ZeroMemory(ticket);
            }
            if (!accepted || identity is null)
            {
                ReleasePeerAdmission(generation);
                admissionReserved = false;
                await RejectSocketAsync(
                    wsContext.WebSocket,
                    WebSocketCloseStatus.PolicyViolation,
                    "authentication rejected").ConfigureAwait(false);
                return;
            }

            var peer = new Peer(id, wsContext.WebSocket, generation, ct, identity);
            try
            {
                await SendClientIdentityAssignmentAsync(peer, id, ct).ConfigureAwait(false);
                if (!CommitPeerAdmission(peer))
                {
                    await ClosePeerAsync(peer, WebSocketCloseStatus.EndpointUnavailable, "server stopped")
                        .ConfigureAwait(false);
                    return;
                }
                admissionReserved = false;
            }
            finally
            {
                if (admissionReserved)
                    ReleasePeerAdmission(generation);
            }
            Exception? receiveFailure = null;
            try
            {
                await ReceiveLoopAsync(peer, ct).ConfigureAwait(false);
            }
            catch (OperationCanceledException) when (ct.IsCancellationRequested)
            {
            }
            catch (Exception ex)
            {
                receiveFailure = ex;
            }
            finally
            {
                _ = TryTerminatePeer(
                    peer,
                    DisconnectReason.ClosedByPeer,
                    receiveFailure?.Message,
                    requireNonLocalOwner: false,
                    abortSocket: false);
            }
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
        }
        catch
        {
            if (wsContext is null)
            {
                try
                {
                    context.Response.StatusCode = 500;
                    context.Response.Close();
                }
                catch
                {
                }
            }
            else
            {
                await RejectSocketAsync(
                    wsContext.WebSocket,
                    WebSocketCloseStatus.PolicyViolation,
                    "authentication rejected").ConfigureAwait(false);
            }
        }
        finally
        {
            wsContext?.WebSocket.Dispose();
            _pendingAuthentication.Release();
        }
    }

#endif

    private async Task ConnectClientAsync(
        ClientWebSocket socket,
        Uri uri,
        byte[] credentialSnapshot,
        ClientId conn,
        long generation,
        CancellationToken ct)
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
                    await socket.SendAsync(
                        authFrame,
                        WebSocketMessageType.Binary,
                        true,
                        authTimeout.Token).ConfigureAwait(false);
                }
                finally
                {
                    CryptographicOperations.ZeroMemory(authFrame);
                }
                identityFrame = await ReceiveOneBinaryMessageAsync(
                    socket,
                    ManagedNetWire.HeaderSize + sizeof(ulong),
                    authTimeout.Token).ConfigureAwait(false);
            }
            if (!ManagedNetWire.TryDecodeClientIdentityAssignment(identityFrame, out ulong assignedId)
                || !TrySetInitialClientIdentity(generation, assignedId))
            {
                throw new NetworkAuthenticationRejectedException();
            }
            peer = new Peer(conn, socket, generation, ct, identity: null);
            if (!AddPeer(peer))
                throw new NetException("WebSocket peer capacity reached.", NetError.Backpressure);
            peerAdmitted = true;
            await ReceiveLoopAsync(peer, ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
        }
        catch (NetworkAuthenticationRejectedException)
        {
            _ = TryQueueEventForGeneration(
                kind: 1,
                conn: conn,
                hasConn: true,
                reason: DisconnectReason.AuthRejected,
                detail: "authentication rejected",
                generation: generation);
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
                    reason: DisconnectReason.Error,
                    detail: ex.Message,
                    generation: generation);
            }
        }
        finally
        {
            CryptographicOperations.ZeroMemory(credentialSnapshot);
            if (peer != null)
            {
                _ = TryTerminatePeer(
                    peer,
                    DisconnectReason.ClosedByPeer,
                    peerFailure?.Message,
                    requireNonLocalOwner: false,
                    abortSocket: false);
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
            if (!IsGenerationActiveLocked(generation)
                || !_client
                || assignedId == 0
                || _authoritativeClientId != 0)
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
            await ClosePeerAsync(
                peer,
                WebSocketCloseStatus.EndpointUnavailable,
                "receive memory budget exhausted").ConfigureAwait(false);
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
                        int maximumFrameBytes = NetworkPayloadLimits.MaxApplicationPayloadBytes
                            + ManagedNetWire.HeaderSize;
                        if (message.Length > maximumFrameBytes - result.Count)
                        {
                            await ClosePeerAsync(peer, WebSocketCloseStatus.MessageTooBig, "frame exceeds limit")
                                .ConfigureAwait(false);
                            return;
                        }
                        if (!TryGrowReceiveBuffer(
                                message,
                                result.Count,
                                maximumFrameBytes,
                                ref reservedCapacity))
                        {
                            await ClosePeerAsync(
                                peer,
                                WebSocketCloseStatus.EndpointUnavailable,
                                "receive memory budget exhausted").ConfigureAwait(false);
                            return;
                        }
                        message.Write(buffer, 0, result.Count);
                    }
                    while (!result.EndOfMessage);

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
                        if (!ManagedNetWire.TryDecodeClientIdentityAssignment(
                                frame.AsSpan(0, frameLength),
                                out ulong assignedId)
                            || !TryApplyClientIdentityAssignment(peer, assignedId))
                        {
                            await ClosePeerAsync(
                                peer,
                                WebSocketCloseStatus.PolicyViolation,
                                "invalid identity assignment").ConfigureAwait(false);
                            return;
                        }
                        continue;
                    }
                    if (!ManagedNetWire.TryDecode(
                            frame.AsSpan(0, frameLength),
                            out ulong typeId,
                            out ChannelKind channel,
                            out byte[] payload))
                    {
                        await ClosePeerAsync(
                            peer,
                            WebSocketCloseStatus.PolicyViolation,
                            "invalid network frame").ConfigureAwait(false);
                        return;
                    }
                    IncomingEnqueueResult enqueue = TryEnqueueIncoming(
                        peer,
                        typeId,
                        new ManagedIncoming(peer.Id, channel, payload));
                    if (enqueue == IncomingEnqueueResult.StalePeer)
                        return;
                    if (enqueue != IncomingEnqueueResult.Accepted)
                    {
                        string reason = enqueue == IncomingEnqueueResult.PeerCapacity
                            ? "peer inbound queue is full"
                            : "inbound queue is full";
                        await ClosePeerAsync(peer, WebSocketCloseStatus.PolicyViolation, reason)
                            .ConfigureAwait(false);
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
            if (!IsGenerationActiveLocked(peer.Generation)
                || !_peers.TryGetValue(peer.Id, out Peer? current)
                || !ReferenceEquals(current, peer)
                || !_client
                || peer.Id.Raw != ServerConnectionId
                || assignedId == 0)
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
