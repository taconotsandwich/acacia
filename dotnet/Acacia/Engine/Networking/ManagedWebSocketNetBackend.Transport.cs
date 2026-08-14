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
    private static async Task CloseSocketAsync(
        WebSocket socket,
        WebSocketCloseStatus status,
        string reason,
        CancellationToken cancellationToken)
    {
        try
        {
            if (socket.State is WebSocketState.Open or WebSocketState.CloseReceived)
                await socket.CloseOutputAsync(status, reason, cancellationToken).ConfigureAwait(false);
        }
        catch
        {
        }
    }

    internal static async Task RejectSocketAsync(
        WebSocket socket,
        WebSocketCloseStatus status,
        string reason)
    {
        try
        {
            using var timeout = new CancellationTokenSource(CloseHandshakeTimeoutMilliseconds);
            await CloseSocketAsync(socket, status, reason, timeout.Token).ConfigureAwait(false);
        }
        finally
        {
            try
            {
                socket.Abort();
            }
            catch
            {
            }
        }
    }

    private async Task<byte[]> ReceiveOneBinaryMessageAsync(
        WebSocket socket,
        int maximumBytes,
        CancellationToken ct)
    {
        int receiveBufferBytes = Math.Min(maximumBytes, 4096);
        if (!_budget.TryReserveFragmentedReceive(receiveBufferBytes))
            throw new NetworkAuthenticationRejectedException();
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
            using var message = new MemoryStream();
            int reservedCapacity = 0;
            try
            {
                while (true)
                {
                    WebSocketReceiveResult result = await socket.ReceiveAsync(buffer, ct).ConfigureAwait(false);
                    if (result.MessageType == WebSocketMessageType.Close
                        || result.MessageType != WebSocketMessageType.Binary
                        || message.Length > maximumBytes - result.Count
                        || !TryGrowReceiveBuffer(
                            message,
                            result.Count,
                            maximumBytes,
                            ref reservedCapacity))
                    {
                        throw new NetworkAuthenticationRejectedException();
                    }
                    message.Write(buffer, 0, result.Count);
                    if (result.EndOfMessage)
                        return message.ToArray();
                }
            }
            finally
            {
                _budget.ReleaseFragmentedReceive(reservedCapacity);
            }
        }
        finally
        {
            _budget.ReleaseFragmentedReceive(receiveBufferBytes);
        }
    }

    private bool TryGrowReceiveBuffer(
        MemoryStream message,
        int incomingBytes,
        int maximumBytes,
        ref int reservedCapacity)
    {
        int requiredCapacity = checked((int)message.Length + incomingBytes);
        if (requiredCapacity <= message.Capacity)
            return true;
        int doubledCapacity = message.Capacity == 0
            ? Math.Min(4096, maximumBytes)
            : message.Capacity <= maximumBytes / 2
                ? message.Capacity * 2
                : maximumBytes;
        int newCapacity = Math.Max(requiredCapacity, doubledCapacity);
        int additionalBytes = newCapacity - message.Capacity;
        if (!_budget.TryReserveFragmentedReceive(additionalBytes))
            return false;
        try
        {
            message.Capacity = newCapacity;
            reservedCapacity += additionalBytes;
            return true;
        }
        catch
        {
            _budget.ReleaseFragmentedReceive(additionalBytes);
            throw;
        }
    }

    private static void ValidateCredentialTransport(
        bool secure,
        string host,
        NetworkCredentialTransportPolicy policy,
        string parameterName)
    {
        if (secure)
            return;
        if (policy != NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment)
        {
            throw new ArgumentException(
                "Join tickets require encrypted WebSocket transport. For a loopback-only development listener, opt into AllowUnencryptedLocalDevelopment explicitly.",
                parameterName);
        }
        if (!NetworkEndpoint.IsLoopbackHost(host))
        {
            throw new ArgumentException(
                "AllowUnencryptedLocalDevelopment is restricted to loopback hosts.",
                parameterName);
        }
    }

    private static void ValidateChannel(ChannelKind channel)
    {
        if (channel != ChannelKind.ReliableOrdered)
        {
            throw new NetException(
                "Managed WebSocket transport supports only ReliableOrdered channels.",
                NetError.Conflict);
        }
    }

    private void StartSendPump(Peer peer)
    {
        _ = TrackTask(PumpSendQueueAsync(peer), peer.Generation);
    }

    private async Task PumpSendQueueAsync(Peer peer)
    {
        while (peer.TryDequeueSend(out SharedOutboundFrame sharedFrame))
        {
            bool terminate = false;
            Exception? failure = null;
            try
            {
                if (peer.CancellationToken.IsCancellationRequested
                    || peer.Socket.State != WebSocketState.Open)
                {
                    terminate = true;
                }
                else
                {
                    await peer.Socket.SendAsync(
                        sharedFrame.Bytes.AsMemory(),
                        WebSocketMessageType.Binary,
                        true,
                        peer.CancellationToken).ConfigureAwait(false);
                }
            }
            catch (OperationCanceledException) when (peer.CancellationToken.IsCancellationRequested)
            {
                terminate = true;
            }
            catch (Exception ex)
            {
                terminate = true;
                failure = ex;
            }
            finally
            {
                peer.CompleteSend(sharedFrame.PayloadBytes);
                sharedFrame.Release(_budget);
            }

            if (!terminate)
                continue;
            _ = TryTerminatePeer(
                peer,
                failure is null ? DisconnectReason.ClosedByPeer : DisconnectReason.Lost,
                failure?.Message,
                requireNonLocalOwner: true,
                abortSocket: true);
            ReleaseDiscardedSends(peer.StopSendPumpAndDrain(), _budget);
            return;
        }
    }

    private static void ReleaseDiscardedSends(
        IReadOnlyList<SharedOutboundFrame> discarded,
        ManagedWebSocketBudget budget)
    {
        foreach (SharedOutboundFrame frame in discarded)
            frame.Release(budget);
    }

    private static async Task SendClientIdentityAssignmentAsync(
        Peer peer,
        ClientId authoritativeId,
        CancellationToken ct)
    {
        byte[] frame = ManagedNetWire.EncodeClientIdentityAssignment(authoritativeId.Raw);
        if (peer.Socket.State != WebSocketState.Open)
            throw new WebSocketException("WebSocket closed before identity assignment.");
        await peer.Socket.SendAsync(
            frame.AsMemory(),
            WebSocketMessageType.Binary,
            true,
            ct).ConfigureAwait(false);
    }

    private (long Generation, CancellationToken Token) BeginRun()
    {
        lock (_lock)
        {
            if (_cts != null)
                throw new InvalidOperationException("WebSocket backend is already active.");
            RetireCompletedBackgroundTasksLocked();
            if (_backgroundTasks.Count != 0)
            {
                throw new InvalidOperationException(
                    "WebSocket backend cleanup is still pending; retry disposal before starting a new run.");
            }
            _generation++;
            _acceptQueuedWork = true;
            _cts = new CancellationTokenSource();
            return (_generation, _cts.Token);
        }
    }

    private bool IsGenerationActive(long generation)
    {
        lock (_lock)
            return IsGenerationActiveLocked(generation);
    }

    private bool IsGenerationActiveLocked(long generation)
    {
        return _acceptQueuedWork && _generation == generation;
    }

    private Task TrackTask(Task task, long generation)
    {
        lock (_lock)
            _backgroundTasks[task] = generation;
        _ = task.ContinueWith(
            completed =>
            {
                lock (_lock)
                    _backgroundTasks.Remove(completed);
            },
            CancellationToken.None,
            TaskContinuationOptions.ExecuteSynchronously,
            TaskScheduler.Default);
        return task;
    }

    private void RetireCompletedBackgroundTasksLocked()
    {
        foreach (Task completed in _backgroundTasks.Keys
            .Where(task => task.IsCompleted)
            .ToArray())
        {
            _backgroundTasks.Remove(completed);
        }
    }

    private static void WaitForTasks(IEnumerable<Task> tasks, int timeoutMilliseconds)
    {
#if ACACIA_BROWSER
        _ = tasks;
        _ = timeoutMilliseconds;
#else
        Task[] pending = tasks.Where(task => !task.IsCompleted).Distinct().ToArray();
        if (pending.Length == 0)
            return;
        try
        {
            _ = Task.WaitAll(pending, timeoutMilliseconds);
        }
        catch (AggregateException)
        {
        }
#endif
    }

    private static string NormalizePath(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
            return "/";
        string trimmed = path.Trim();
        if (!trimmed.StartsWith("/", StringComparison.Ordinal))
            trimmed = "/" + trimmed;
        return trimmed;
    }

    private static byte EncodeDisconnect(DisconnectReason reason) => reason switch
    {
        DisconnectReason.ClosedByPeer => 0,
        DisconnectReason.Lost => 2,
        DisconnectReason.AuthRejected => 3,
        _ => 4,
    };

}
