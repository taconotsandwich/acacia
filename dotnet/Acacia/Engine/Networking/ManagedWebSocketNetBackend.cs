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

internal sealed partial class ManagedWebSocketNetBackend : INetBackend
{
    private const int ServerConnectionId = 1;
    internal const int MaxEventCount = 2048;
    internal const int MaxInboxMessageCount = 1024;
    internal const int MaxInboxPayloadBytes = NetworkPayloadLimits.MaxApplicationPayloadBytes;
    internal const int MaxInboxMessageCountPerPeer = 64;
    internal const int MaxInboxPayloadBytesPerPeer =
        NetworkPayloadLimits.MaxApplicationPayloadBytes;
    internal const int MaxInboxQueuedPayloadBytes = 32 * 1024 * 1024;
    internal const int MaxPeerCount = 1024;
    internal const int MaxPendingAuthenticationCount = 128;
    internal const int MaxPendingSendCount = 256;
    internal const int MaxPendingSendBytes = NetworkPayloadLimits.MaxApplicationPayloadBytes;
    internal const int MaxGlobalPendingSendCount = 4096;
    internal const int MaxGlobalPendingSendBytes =
        ManagedNetWire.HeaderSize + NetworkPayloadLimits.MaxApplicationPayloadBytes;
    internal const int MaxFragmentedReceiveBytes = 64 * 1024 * 1024;
    internal const int CloseHandshakeTimeoutMilliseconds = 250;
    private const int AuthenticationTimeoutMilliseconds = 5000;
    private const int StopTaskWaitMilliseconds = 750;
    private readonly object _lock = new();
    private readonly Dictionary<ulong, ChannelKind> _sendTypes = new();
    private readonly Dictionary<ulong, Queue<ManagedIncoming>> _inboxes = new();
    private readonly Dictionary<ClientId, PeerInboxUsage> _inboxUsageByPeer = new();
    private readonly Queue<FfiNetEvent> _events = new();
    private readonly Dictionary<ClientId, Peer> _peers = new();
    private readonly Dictionary<Task, long> _backgroundTasks = new();
    private readonly SemaphoreSlim _pendingAuthentication =
        new(MaxPendingAuthenticationCount, MaxPendingAuthenticationCount);
    private readonly ManagedWebSocketBudget _budget = new(
        MaxGlobalPendingSendCount,
        MaxGlobalPendingSendBytes,
        MaxFragmentedReceiveBytes);
    private CancellationTokenSource? _cts;
    private ClientWebSocket? _clientSocket;
    private Task? _clientTask;
#if !ACACIA_BROWSER
    private long _nextServerClientId;
#endif
    private bool _client;
    private ulong _authoritativeClientId;
    private int _inboxMessageCount;
    private int _inboxPayloadBytes;
    private int _reservedPeerAdmissions;
    private int _reservedConnectedEvents;
    private ulong _droppedEventCount;
    private bool _acceptQueuedWork = true;
    private long _generation;

#if !ACACIA_BROWSER
    private System.Net.HttpListener? _listener;
    private Task? _acceptTask;
#endif

    public NetworkTransportKind Kind => NetworkTransportKind.WebSocket;

    public ulong DroppedEventCount
    {
        get
        {
            lock (_lock)
                return _droppedEventCount;
        }
    }

    public ClientId LocalClientId
    {
        get
        {
            lock (_lock)
                return new ClientId(_authoritativeClientId);
        }
    }

    public void Tick()
    {
    }

    public void Listen(NetworkServerOptions options)
    {
        ArgumentNullException.ThrowIfNull(options);
        if (options.Transport != NetworkTransportKind.WebSocket)
            throw new ArgumentException("WebSocket backend requires WebSocket server options.", nameof(options));
        if (options.Port == 0)
            throw new ArgumentException("WebSocket server port must be non-zero.", nameof(options));
        ArgumentNullException.ThrowIfNull(options.Authenticator);

#if ACACIA_BROWSER
        throw new PlatformNotSupportedException("Browser builds cannot start a WebSocket server.");
#else
        if (_listener != null)
            throw new InvalidOperationException("WebSocket server is already listening.");

        string host = string.IsNullOrWhiteSpace(options.Host) ? "127.0.0.1" : options.Host.Trim();
        ValidateCredentialTransport(options.Secure, host, options.CredentialTransportPolicy, nameof(options));
        string path = NormalizePath(options.Path);
        string scheme = options.Secure ? "https" : "http";
        string prefix = $"{scheme}://{host}:{options.Port}{path}";
        if (!prefix.EndsWith("/", StringComparison.Ordinal))
            prefix += "/";

        (long generation, CancellationToken token) = BeginRun();
        var listener = new System.Net.HttpListener();
        listener.Prefixes.Add(prefix);
        listener.Start();
        _listener = listener;
        _acceptTask = TrackTask(
            AcceptLoopAsync(listener, options.Authenticator, generation, token),
            generation);
#endif
    }

    public ClientId Connect(NetworkClientOptions options)
    {
        ArgumentNullException.ThrowIfNull(options);
        if (options.Endpoint.Transport != NetworkTransportKind.WebSocket)
            throw new ArgumentException("WebSocket backend requires a WebSocket endpoint.", nameof(options));
        if (_clientSocket != null)
            throw new InvalidOperationException("WebSocket client is already active.");
        ArgumentNullException.ThrowIfNull(options.Credentials);
        ValidateCredentialTransport(
            options.Endpoint.Secure,
            options.Endpoint.Host,
            options.CredentialTransportPolicy,
            nameof(options));

        (long generation, CancellationToken token) = BeginRun();
        lock (_lock)
        {
            _authoritativeClientId = 0;
            _client = true;
        }
        var socket = new ClientWebSocket();
        _clientSocket = socket;
        var conn = new ClientId(ServerConnectionId);
        byte[] credentialSnapshot = options.Credentials.CreateSnapshot();
        _clientTask = TrackTask(
            ConnectClientAsync(
                socket,
                options.Endpoint.ToUri(),
                credentialSnapshot,
                conn,
                generation,
                token),
            generation);
        return conn;
    }

    public void Disconnect(ClientId conn)
    {
        Peer? peer;
        lock (_lock)
        {
            if (!_peers.TryGetValue(conn, out peer)
                || peer is null
                || !peer.TryBeginLocalDisconnect())
            {
                return;
            }
        }

        peer.CancelSends();
        ReleaseDiscardedSends(peer.StopSendPumpAndDrain(), _budget);
        _ = TrackTask(
            DisconnectPeerAsync(peer),
            peer.Generation);
    }

    public IReadOnlyCollection<ClientId> ConnectionsSnapshot()
    {
        lock (_lock)
        {
            var result = new ClientId[_peers.Count];
            _peers.Keys.CopyTo(result, 0);
            return result;
        }
    }

    public bool TryGetAuthenticatedIdentity(ClientId client, out JoinTicketIdentity? identity)
    {
        lock (_lock)
        {
            if (!_peers.TryGetValue(client, out Peer? peer) || peer.Identity is null)
            {
                identity = null;
                return false;
            }
            JoinTicketIdentity source = peer.Identity;
            identity = new JoinTicketIdentity(
                source.Subject,
                source.IssuedAt,
                source.ExpiresAt,
                source.Claims.ToArray());
            return true;
        }
    }

    public void Stop()
    {
        List<Peer> peers;
        CancellationTokenSource? cts;
        ClientWebSocket? clientSocket;
        long stoppedGeneration;
        lock (_lock)
        {
            stoppedGeneration = _generation;
            _generation++;
            _acceptQueuedWork = false;
            cts = _cts;
            _cts = null;
            clientSocket = _clientSocket;
            _clientSocket = null;
            peers = new List<Peer>(_peers.Values);
            _peers.Clear();
            _events.Clear();
            foreach (Queue<ManagedIncoming> queue in _inboxes.Values)
                queue.Clear();
            _inboxUsageByPeer.Clear();
            _inboxMessageCount = 0;
            _inboxPayloadBytes = 0;
            _reservedPeerAdmissions = 0;
            _reservedConnectedEvents = 0;
            _authoritativeClientId = 0;
            _client = false;
        }

#if !ACACIA_BROWSER
        try { _listener?.Stop(); } catch { }
        _listener?.Close();
        _listener = null;
#endif
        cts?.Cancel();
        clientSocket?.Abort();
        foreach (Peer peer in peers)
        {
            peer.CancelSends();
            peer.MarkRemoved();
        }
#if ACACIA_BROWSER
        foreach (Peer peer in peers)
        {
            ReleaseDiscardedSends(peer.StopSendPumpAndDrain(), _budget);
            peer.Socket.Abort();
            peer.Socket.Dispose();
        }
        clientSocket?.Dispose();
        lock (_lock)
            _backgroundTasks.Clear();
        _clientTask = null;
        cts?.Dispose();
        return;
#else
        Task[] background;
        lock (_lock)
        {
            background = _backgroundTasks
                .Where(pair => pair.Value == stoppedGeneration)
                .Select(pair => pair.Key)
                .ToArray();
        }
        WaitForTasks(background, 100);
        Task[] closeTasks = new Task[peers.Count];
        for (int i = 0; i < peers.Count; i++)
        {
            closeTasks[i] = TrackTask(
                ClosePeerAsync(peers[i], WebSocketCloseStatus.NormalClosure, "stop"),
                stoppedGeneration);
        }
        WaitForTasks(closeTasks.Concat(background), StopTaskWaitMilliseconds);
        foreach (Peer peer in peers)
        {
            peer.Socket.Abort();
            peer.Socket.Dispose();
        }
        clientSocket?.Dispose();
        Task[] retired;
        lock (_lock)
            retired = _backgroundTasks.Keys.ToArray();
        WaitForTasks(retired, StopTaskWaitMilliseconds);
        _clientTask = null;
        _acceptTask = null;
        cts?.Dispose();
#endif
    }

    internal bool IsQuiescedForPlayExit
    {
        get
        {
            lock (_lock)
            {
                RetireCompletedBackgroundTasksLocked();
                return _backgroundTasks.Count == 0
                    && _peers.Count == 0
                    && _cts is null
                    && (_clientTask is null || _clientTask.IsCompleted)
#if !ACACIA_BROWSER
                    && (_acceptTask is null || _acceptTask.IsCompleted)
#endif
                    ;
            }
        }
    }

    internal bool WaitForPlayExitQuiescence()
    {
#if ACACIA_BROWSER
        lock (_lock)
        {
            _backgroundTasks.Clear();
            _clientTask = null;
        }
#else
        Task[] background;
        lock (_lock)
            background = _backgroundTasks.Keys.ToArray();
        WaitForTasks(background, StopTaskWaitMilliseconds);
#endif
        return IsQuiescedForPlayExit;
    }

    internal void RetainCompletedBackgroundTaskForTesting(Task task)
    {
        ArgumentNullException.ThrowIfNull(task);
        if (!task.IsCompleted)
            throw new ArgumentException("The retained test task must be complete.", nameof(task));
        lock (_lock)
            _backgroundTasks[task] = _generation;
    }

    public void RegisterSend(ulong typeId, ChannelKind channel)
    {
        ValidateChannel(channel);
        lock (_lock)
        {
            if (_sendTypes.TryGetValue(typeId, out ChannelKind existing) && existing != channel)
                throw new NetException("Network message type is already registered with a different channel.", NetError.Conflict);
            _sendTypes[typeId] = channel;
        }
    }

    public void RegisterRecv(ulong typeId, ChannelKind channel)
    {
        ValidateChannel(channel);
        lock (_lock)
        {
            if (!_inboxes.ContainsKey(typeId))
                _inboxes[typeId] = new Queue<ManagedIncoming>();
        }
    }

    public void SendBytes(ClientId target, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        ValidateChannel(channel);
        if (payload.Length > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            throw new NetException("WebSocket payload exceeds the application payload limit.", NetError.FrameTooLarge);
        Peer peer;
        lock (_lock)
        {
            if (!_peers.TryGetValue(target, out Peer? found)
                || found.IsLocalDisconnectStarted)
                throw new NetException("Target connection is not active.", NetError.NotConnected);
            peer = found;
        }
        byte[] frame = ManagedNetWire.Encode(typeId, channel, payload);
        bool startPump;
        lock (_lock)
        {
            if (!_peers.TryGetValue(target, out Peer? current)
                || !ReferenceEquals(current, peer)
                || peer.IsLocalDisconnectStarted)
            {
                throw new NetException("Target connection is not active.", NetError.NotConnected);
            }
            if (!peer.CanEnqueueSend(payload.Length))
                throw new NetException("WebSocket peer outbound queue is full.", NetError.Backpressure);
            var sharedFrame = new SharedOutboundFrame(frame, payload.Length, recipientCount: 1);
            if (!_budget.TryReserveOutbound(recipientCount: 1, frame.Length))
                throw new NetException("WebSocket global outbound queue is full.", NetError.Backpressure);
            startPump = peer.EnqueueReservedSend(sharedFrame);
        }
        if (startPump)
            StartSendPump(peer);
    }

    public void BroadcastBytes(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        ValidateChannel(channel);
        if (payload.Length > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            throw new NetException("WebSocket payload exceeds the application payload limit.", NetError.FrameTooLarge);
        byte[] frame = ManagedNetWire.Encode(typeId, channel, payload);
        List<Peer> pumps = new();
        lock (_lock)
        {
            Peer[] recipients = _peers.Values
                .Where(peer => !peer.IsLocalDisconnectStarted)
                .ToArray();
            if (recipients.Length == 0)
                return;
            foreach (Peer peer in recipients)
            {
                if (!peer.CanEnqueueSend(payload.Length))
                    throw new NetException("WebSocket peer outbound queue is full.", NetError.Backpressure);
            }
            var sharedFrame = new SharedOutboundFrame(frame, payload.Length, recipients.Length);
            if (!_budget.TryReserveOutbound(recipients.Length, frame.Length))
                throw new NetException("WebSocket global outbound queue is full.", NetError.Backpressure);
            foreach (Peer peer in recipients)
            {
                if (peer.EnqueueReservedSend(sharedFrame))
                    pumps.Add(peer);
            }
        }
        foreach (Peer peer in pumps)
            StartSendPump(peer);
    }

    public uint RpcSend(ulong typeId, byte targetKind, ulong targetConn, ReadOnlySpan<byte> payload)
    {
        switch (targetKind)
        {
            case 0:
                SendBytes(new ClientId(targetConn), typeId, ChannelKind.ReliableOrdered, payload);
                return (uint)NetError.None;
            case 1:
                BroadcastBytes(typeId, ChannelKind.ReliableOrdered, payload);
                return (uint)NetError.None;
            default:
                return (uint)NetError.NotConnected;
        }
    }

    public int DrainEvents(Span<FfiNetEvent> destination)
    {
        lock (_lock)
        {
            int count = Math.Min(destination.Length, _events.Count);
            for (int i = 0; i < count; i++)
                destination[i] = _events.Dequeue();
            return count;
        }
    }

    public int InboxLen(ulong typeId)
    {
        lock (_lock)
            return _inboxes.TryGetValue(typeId, out Queue<ManagedIncoming>? queue) ? queue.Count : 0;
    }

    public int InboxNextPayloadLen(ulong typeId)
    {
        lock (_lock)
        {
            return _inboxes.TryGetValue(typeId, out Queue<ManagedIncoming>? queue)
                && queue.Count > 0
                    ? queue.Peek().Payload.Length
                    : 0;
        }
    }

    public int DrainInbox(
        ulong typeId,
        FfiRawIncoming[] records,
        int recordCapacity,
        byte[] payloadBuffer,
        int payloadCapacity,
        out int payloadUsed)
    {
        payloadUsed = 0;
        lock (_lock)
        {
            if (!_inboxes.TryGetValue(typeId, out Queue<ManagedIncoming>? queue))
                return 0;

            int written = 0;
            while (written < recordCapacity && queue.Count > 0)
            {
                ManagedIncoming next = queue.Peek();
                if (next.Payload.Length > payloadCapacity - payloadUsed)
                    break;

                queue.Dequeue();
                _inboxMessageCount--;
                _inboxPayloadBytes -= next.Payload.Length;
                ReleasePeerInboxUsageLocked(next);
                next.Payload.CopyTo(payloadBuffer.AsSpan(payloadUsed));
                records[written] = new FfiRawIncoming
                {
                    From = next.From.Raw,
                    Channel = (byte)next.Channel,
                    PayloadOffset = (uint)payloadUsed,
                    PayloadLen = (uint)next.Payload.Length,
                };
                payloadUsed += next.Payload.Length;
                written++;
            }
            return written;
        }
    }

    public void Dispose()
    {
        Stop();
    }

}
