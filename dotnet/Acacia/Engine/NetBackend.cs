using System.Buffers.Binary;
using System.Collections.Generic;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal static class NetworkPayloadLimits
{
    internal const int MaxTransportFrameBytes = 16 * 1024 * 1024;
    internal const int NativeCodecHeaderBytes = 1 + 1 + 8 + 4;
    internal const int MaxApplicationPayloadBytes =
        MaxTransportFrameBytes - NativeCodecHeaderBytes;
}

internal interface INetBackend : IDisposable
{
    NetworkTransportKind Kind { get; }
    void Tick();
    void Listen(NetworkServerOptions options);
    ClientId Connect(NetworkClientOptions options);
    void Disconnect(ClientId conn);
    IReadOnlyCollection<ClientId> ConnectionsSnapshot();
    void Stop();
    void RegisterSend(ulong typeId, ChannelKind channel);
    void RegisterRecv(ulong typeId, ChannelKind channel);
    void SendBytes(ClientId target, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload);
    void BroadcastBytes(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload);
    uint RpcSend(ulong typeId, byte targetKind, ulong targetConn, ReadOnlySpan<byte> payload);
    int DrainEvents(Span<FfiNetEvent> destination);
    int InboxLen(ulong typeId);
    int InboxNextPayloadLen(ulong typeId);
    int DrainInbox(
        ulong typeId,
        FfiRawIncoming[] records,
        int recordCapacity,
        byte[] payloadBuffer,
        int payloadCapacity,
        out int payloadUsed);
    ClientId LocalClientId { get; }
    ulong DroppedEventCount { get; }
}

internal sealed class NativeNetBackend : INetBackend
{
    private bool _active;

    public NetworkTransportKind Kind => NetworkTransportKind.Quic;
    public ulong DroppedEventCount => 0;

    public void Tick()
    {
    }

    public void Listen(NetworkServerOptions options)
    {
        StartAuthority(options, hostMode: false);
        _active = true;
    }

    internal void Host(NetworkServerOptions options)
    {
        StartAuthority(options, hostMode: true);
        _active = true;
    }

    private static void StartAuthority(NetworkServerOptions options, bool hostMode)
    {
        ValidateServerOptions(options, NetworkTransportKind.Quic);
        QuicServerIdentity identity = options.QuicIdentity
            ?? throw new ArgumentException("QUIC server identity is required.", nameof(options));
        string host = string.IsNullOrWhiteSpace(options.Host) ? "[::]" : options.Host.Trim();
        string addr = QuicEndpointResolver.ResolveOne(host, options.Port).ToString();
        byte[] utf8 = RuntimeReferenceGuards.GetUtf8Bytes(addr, nameof(options));
        QuicServerCredentialSnapshot credentials = identity.CreateCredentialSnapshot();
        try
        {
            uint status = credentials.StartAuthority(utf8, hostMode);
            NetStatus.ThrowIfError(
                status,
                hostMode
                    ? "acacia_net_quic_host_with_identity"
                    : "acacia_net_quic_listen_with_identity");
        }
        finally
        {
            // The snapshot owns a cold-path copy of the private key. Always
            // zero it after the synchronous FFI startup call, even on error.
            credentials.Dispose();
        }
    }

    public ClientId Connect(NetworkClientOptions options)
    {
        ArgumentNullException.ThrowIfNull(options);
        if (options.Endpoint.Transport != NetworkTransportKind.Quic)
            throw new ArgumentException("Native QUIC backend requires a QUIC endpoint.", nameof(options));
        QuicClientTrust trust = options.QuicTrust
            ?? throw new ArgumentException("QUIC client trust and TLS server name are required.", nameof(options));
        byte[] serverName = RuntimeReferenceGuards.GetUtf8Bytes(trust.ServerName, nameof(options));
        IReadOnlyList<IPEndPoint> candidates = QuicEndpointResolver.Resolve(options.Endpoint);
        // Native connect returns after scheduling the handshake, not after it
        // succeeds. Select the resolver's first candidate honestly; a loop here
        // would look like failover while every later candidate is unreachable
        // after the first asynchronous dial is accepted.
        byte[] address = RuntimeReferenceGuards.GetUtf8Bytes(candidates[0].ToString(), nameof(options));
        unsafe
        {
            ulong outConn = 0;
            fixed (byte* addressPtr = address)
            fixed (byte* serverNamePtr = serverName)
            {
                uint status = trust.Kind switch
                {
                    QuicTrustKind.WebPki => NativeMethods.acacia_net_quic_connect_webpki(
                        (IntPtr)addressPtr,
                        address.Length,
                        (IntPtr)serverNamePtr,
                        serverName.Length,
                        (IntPtr)(&outConn)),
                    QuicTrustKind.CustomRoots => ConnectWithCertificateSlices(
                        addressPtr,
                        address.Length,
                        serverNamePtr,
                        serverName.Length,
                        trust.Certificates,
                        &outConn),
                    QuicTrustKind.PinnedCertificate => ConnectWithPinnedCertificate(
                        addressPtr,
                        address.Length,
                        serverNamePtr,
                        serverName.Length,
                        trust.Certificates[0],
                        &outConn),
                    _ => throw new InvalidOperationException("Unknown QUIC trust policy."),
                };
                NetStatus.ThrowIfError(status, $"acacia_net_quic_connect_{trust.Kind}");
            }
            _active = true;
            return new ClientId(outConn);
        }
    }

    private static unsafe uint ConnectWithCertificateSlices(
        byte* addressPtr,
        int addressLength,
        byte* serverNamePtr,
        int serverNameLength,
        IReadOnlyList<byte[]> certificates,
        ulong* outConn)
    {
        var handles = new RuntimeGCHandle[certificates.Count];
        var slices = new FfiByteSlice[certificates.Count];
        try
        {
            for (int i = 0; i < certificates.Count; i++)
            {
                handles[i] = RuntimeGCHandle.Alloc(certificates[i], GCHandleType.Pinned);
                slices[i] = new FfiByteSlice
                {
                    Ptr = handles[i].AddrOfPinnedObject(),
                    Len = certificates[i].Length,
                };
            }
            fixed (FfiByteSlice* rootsPtr = slices)
            {
                return NativeMethods.acacia_net_quic_connect_custom_roots(
                    (IntPtr)addressPtr,
                    addressLength,
                    (IntPtr)serverNamePtr,
                    serverNameLength,
                    (IntPtr)rootsPtr,
                    slices.Length,
                    (IntPtr)outConn);
            }
        }
        finally
        {
            foreach (RuntimeGCHandle handle in handles)
            {
                if (handle.IsAllocated)
                    handle.Free();
            }
        }
    }

    private static unsafe uint ConnectWithPinnedCertificate(
        byte* addressPtr,
        int addressLength,
        byte* serverNamePtr,
        int serverNameLength,
        byte[] certificate,
        ulong* outConn)
    {
        fixed (byte* certificatePtr = certificate)
        {
            return NativeMethods.acacia_net_quic_connect_pinned_certificate(
                (IntPtr)addressPtr,
                addressLength,
                (IntPtr)serverNamePtr,
                serverNameLength,
                (IntPtr)certificatePtr,
                certificate.Length,
                (IntPtr)outConn);
        }
    }

    public void Disconnect(ClientId conn)
    {
        uint status = NativeMethods.acacia_net_disconnect(conn.Raw);
        _ = status;
    }

    public IReadOnlyCollection<ClientId> ConnectionsSnapshot()
    {
        int count = 0;
        unsafe
        {
            uint probe = NativeMethods.acacia_net_connections(IntPtr.Zero, 0, (IntPtr)(&count));
            if (probe != 0)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return Array.Empty<ClientId>();
            }
        }
        if (count <= 0)
            return Array.Empty<ClientId>();

        ulong[] raw = new ulong[count];
        int wrote = 0;
        unsafe
        {
            fixed (ulong* p = raw)
            {
                uint status = NativeMethods.acacia_net_connections(
                    (IntPtr)p,
                    raw.Length,
                    (IntPtr)(&wrote));
                if (status != 0)
                {
                    NetStatus.ConsumeAndIgnoreLastError();
                    return Array.Empty<ClientId>();
                }
            }
        }

        var result = new ClientId[wrote];
        for (int i = 0; i < wrote; i++)
            result[i] = new ClientId(raw[i]);
        return result;
    }

    public void Stop()
    {
        if (!_active)
            return;
        uint status = NativeMethods.acacia_net_stop();
        NetStatus.ThrowIfError(status, "acacia_net_stop");
        _active = false;
    }

    public void RegisterSend(ulong typeId, ChannelKind channel)
    {
        uint status = NativeMethods.acacia_net_register_send(typeId, (byte)channel);
        if (status == (uint)NetError.Conflict)
        {
            NetStatus.ConsumeAndIgnoreLastError();
            return;
        }
        NetStatus.ThrowIfError(status, "acacia_net_register_send");
    }

    public void RegisterRecv(ulong typeId, ChannelKind channel)
    {
        uint status = NativeMethods.acacia_net_register_recv(typeId, (byte)channel);
        NetStatus.ThrowIfError(status, "acacia_net_register_recv");
    }

    public void SendBytes(ClientId target, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        unsafe
        {
            fixed (byte* ptr = payload)
            {
                uint status = NativeMethods.acacia_net_send_bytes(
                    target.Raw,
                    typeId,
                    (byte)channel,
                    (IntPtr)ptr,
                    payload.Length);
                NetStatus.ThrowIfError(status, "acacia_net_send_bytes");
            }
        }
    }

    public void BroadcastBytes(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        unsafe
        {
            fixed (byte* ptr = payload)
            {
                uint status = NativeMethods.acacia_net_broadcast_bytes(
                    typeId,
                    (byte)channel,
                    (IntPtr)ptr,
                    payload.Length);
                NetStatus.ThrowIfError(status, "acacia_net_broadcast_bytes");
            }
        }
    }

    public uint RpcSend(ulong typeId, byte targetKind, ulong targetConn, ReadOnlySpan<byte> payload)
    {
        unsafe
        {
            fixed (byte* ptr = payload)
            {
                return NativeMethods.acacia_net_rpc_send(typeId, targetKind, targetConn, (IntPtr)ptr, payload.Length);
            }
        }
    }

    public int DrainEvents(Span<FfiNetEvent> destination)
    {
        unsafe
        {
            int written = 0;
            fixed (FfiNetEvent* dst = destination)
            {
                uint status = NativeMethods.acacia_net_drain_events(
                    (IntPtr)dst,
                    destination.Length,
                    (IntPtr)(&written));
                if (status != 0)
                {
                    NetStatus.ConsumeAndIgnoreLastError();
                    return 0;
                }
            }
            return written;
        }
    }

    public int InboxLen(ulong typeId)
    {
        unsafe
        {
            int len = 0;
            uint status = NativeMethods.acacia_net_inbox_len(typeId, (IntPtr)(&len));
            if (status != 0)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return 0;
            }
            return len;
        }
    }

    public int InboxNextPayloadLen(ulong typeId)
    {
        unsafe
        {
            int len = 0;
            uint status = NativeMethods.acacia_net_inbox_next_payload_len(typeId, (IntPtr)(&len));
            if (status != 0)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return 0;
            }
            return len;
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
        unsafe
        {
            int written = 0;
            int used = 0;
            fixed (FfiRawIncoming* rp = records)
            fixed (byte* pp = payloadBuffer)
            {
                uint status = NativeMethods.acacia_net_inbox_drain(
                    typeId,
                    (IntPtr)rp,
                    recordCapacity,
                    (IntPtr)pp,
                    payloadCapacity,
                    (IntPtr)(&written),
                    (IntPtr)(&used));
                if (status != 0)
                {
                    NetStatus.ConsumeAndIgnoreLastError();
                    payloadUsed = 0;
                    return 0;
                }
            }
            payloadUsed = used;
            return written;
        }
    }

    public ClientId LocalClientId
    {
        get
        {
            unsafe
            {
                ulong raw = 0;
                uint status = NativeMethods.acacia_net_local_client_id((IntPtr)(&raw));
                NetStatus.ThrowIfError(status, "acacia_net_local_client_id");
                return new ClientId(raw);
            }
        }
    }

    public void Dispose()
    {
        if (!_active)
            return;
        uint status = NativeMethods.acacia_net_stop();
        _active = false;
        if (status != 0)
            NetStatus.ConsumeAndIgnoreLastError();
    }

    private static void ValidateServerOptions(NetworkServerOptions options, NetworkTransportKind transport)
    {
        ArgumentNullException.ThrowIfNull(options);
        if (options.Transport != transport)
            throw new ArgumentException($"Server options must use {transport}.", nameof(options));
        if (options.Port == 0)
            throw new ArgumentException("Server port must be non-zero.", nameof(options));
    }
}

internal static class QuicEndpointResolver
{
    internal const int MaxCandidates = 8;

    public static IReadOnlyList<IPEndPoint> Resolve(NetworkEndpoint endpoint)
    {
        if (endpoint.Transport != NetworkTransportKind.Quic)
            throw new ArgumentException("Endpoint must use QUIC.", nameof(endpoint));
        if (endpoint.Port == 0)
            throw new ArgumentException("QUIC endpoint port must be non-zero.", nameof(endpoint));

        string host = UnwrapIpv6Brackets(endpoint.Host);
        if (IPAddress.TryParse(host, out IPAddress? literal))
            return SelectCandidates(endpoint.Port, new[] { literal });

        IPAddress[] resolved;
        try
        {
            resolved = Dns.GetHostAddresses(host);
        }
        catch (SocketException ex)
        {
            throw new NetException(
                $"QUIC endpoint host '{host}' could not be resolved: {ex.Message}",
                NetError.Transport);
        }

        IReadOnlyList<IPEndPoint> candidates = SelectCandidates(endpoint.Port, resolved);
        if (candidates.Count == 0)
        {
            throw new NetException(
                $"QUIC endpoint host '{host}' resolved no IPv4 or IPv6 addresses.",
                NetError.Transport);
        }
        return candidates;
    }

    internal static IPEndPoint ResolveOne(string host, ushort port)
    {
        var endpoint = new NetworkEndpoint(NetworkTransportKind.Quic, host, port);
        return Resolve(endpoint)[0];
    }

    internal static IReadOnlyList<IPEndPoint> SelectCandidates(
        ushort port,
        IEnumerable<IPAddress> addresses)
    {
        var result = new List<IPEndPoint>(MaxCandidates);
        var seen = new HashSet<IPAddress>();
        foreach (IPAddress address in addresses)
        {
            if (address.AddressFamily is not AddressFamily.InterNetwork
                and not AddressFamily.InterNetworkV6)
            {
                continue;
            }
            if (!seen.Add(address))
                continue;
            result.Add(new IPEndPoint(address, port));
            if (result.Count == MaxCandidates)
                break;
        }
        return result;
    }

    private static string UnwrapIpv6Brackets(string host)
    {
        string trimmed = host.Trim();
        return trimmed.Length >= 2
            && trimmed[0] == '['
            && trimmed[^1] == ']'
                ? trimmed[1..^1]
                : trimmed;
    }
}

internal sealed class ManagedWebSocketNetBackend : INetBackend
{
    private const int ServerConnectionId = 1;
    internal const int MaxEventCount = 2048;
    internal const int MaxInboxMessageCount = 1024;
    internal const int MaxInboxPayloadBytes = NetworkPayloadLimits.MaxApplicationPayloadBytes;
    internal const int MaxPeerCount = 1024;
    private const int MaxPendingSendCount = 256;
    private const int MaxPendingSendBytes = NetworkPayloadLimits.MaxApplicationPayloadBytes;
    private const int StopTaskWaitMilliseconds = 750;
    private readonly object _lock = new();
    private readonly Dictionary<ulong, ChannelKind> _sendTypes = new();
    private readonly Dictionary<ulong, Queue<ManagedIncoming>> _inboxes = new();
    private readonly Queue<FfiNetEvent> _events = new();
    private readonly Dictionary<ClientId, Peer> _peers = new();
    private readonly Dictionary<Task, long> _backgroundTasks = new();
    private CancellationTokenSource? _cts;
    private ClientWebSocket? _clientSocket;
    private Task? _clientTask;
    private long _nextServerClientId;
    private bool _client;
    private ulong _authoritativeClientId;
    private int _inboxMessageCount;
    private int _inboxPayloadBytes;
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
                return _client ? new ClientId(_authoritativeClientId) : ClientId.None;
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

#if ACACIA_BROWSER
        throw new PlatformNotSupportedException("Browser builds cannot start a WebSocket server.");
#else
        if (_listener != null)
            throw new InvalidOperationException("WebSocket server is already listening.");

        string host = string.IsNullOrWhiteSpace(options.Host) ? "127.0.0.1" : options.Host.Trim();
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
        _acceptTask = TrackTask(AcceptLoopAsync(listener, generation, token), generation);
#endif
    }

    public ClientId Connect(NetworkClientOptions options)
    {
        ArgumentNullException.ThrowIfNull(options);
        if (options.Endpoint.Transport != NetworkTransportKind.WebSocket)
            throw new ArgumentException("WebSocket backend requires a WebSocket endpoint.", nameof(options));
        if (_clientSocket != null)
            throw new InvalidOperationException("WebSocket client is already active.");

        (long generation, CancellationToken token) = BeginRun();
        lock (_lock)
        {
            _authoritativeClientId = 0;
            _client = true;
        }
        var socket = new ClientWebSocket();
        _clientSocket = socket;
        var conn = new ClientId(ServerConnectionId);
        _clientTask = TrackTask(
            ConnectClientAsync(socket, options.Endpoint.ToUri(), conn, generation, token),
            generation);
        return conn;
    }

    public void Disconnect(ClientId conn)
    {
        Peer? peer;
        lock (_lock)
        {
            _peers.TryGetValue(conn, out peer);
        }
        if (peer == null)
            return;

        _ = TrackTask(
            ClosePeerAsync(peer, WebSocketCloseStatus.NormalClosure, "disconnect"),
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
            _inboxMessageCount = 0;
            _inboxPayloadBytes = 0;
            _authoritativeClientId = 0;
            _client = false;
        }

        Task[] closeTasks = new Task[peers.Count];
        for (int i = 0; i < peers.Count; i++)
            closeTasks[i] = ClosePeerAsync(peers[i], WebSocketCloseStatus.NormalClosure, "stop");

#if !ACACIA_BROWSER
        try { _listener?.Stop(); } catch { }
        _listener?.Close();
        _listener = null;
#endif
        cts?.Cancel();
        Task[] background;
        lock (_lock)
        {
            background = _backgroundTasks
                .Where(pair => pair.Value == stoppedGeneration)
                .Select(pair => pair.Key)
                .ToArray();
        }
        WaitForTasks(closeTasks.Concat(background), StopTaskWaitMilliseconds);
        foreach (Peer peer in peers)
        {
            peer.Socket.Abort();
            peer.Socket.Dispose();
        }
        clientSocket?.Abort();
        clientSocket?.Dispose();
        WaitForTasks(background, 100);
        _clientTask = null;
#if !ACACIA_BROWSER
        _acceptTask = null;
#endif
        cts?.Dispose();
    }

    public void RegisterSend(ulong typeId, ChannelKind channel)
    {
        lock (_lock)
        {
            if (_sendTypes.TryGetValue(typeId, out ChannelKind existing) && existing != channel)
                throw new NetException("Network message type is already registered with a different channel.", NetError.Conflict);
            _sendTypes[typeId] = channel;
        }
    }

    public void RegisterRecv(ulong typeId, ChannelKind channel)
    {
        _ = channel;
        lock (_lock)
        {
            if (!_inboxes.ContainsKey(typeId))
                _inboxes[typeId] = new Queue<ManagedIncoming>();
        }
    }

    public void SendBytes(ClientId target, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        if (payload.Length > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            throw new NetException("WebSocket payload exceeds the application payload limit.", NetError.FrameTooLarge);
        Peer peer;
        lock (_lock)
        {
            if (!_peers.TryGetValue(target, out Peer? found))
                throw new NetException("Target connection is not active.", NetError.NotConnected);
            peer = found;
        }
        if (!peer.TryReserveSend(payload.Length))
            throw new NetException("WebSocket outbound queue is full.", NetError.Backpressure);
        try
        {
            _ = TrackTask(
                SendFrameAsync(peer, typeId, channel, payload.ToArray()),
                peer.Generation);
        }
        catch
        {
            peer.ReleaseSend(payload.Length);
            throw;
        }
    }

    public void BroadcastBytes(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        if (payload.Length > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            throw new NetException("WebSocket payload exceeds the application payload limit.", NetError.FrameTooLarge);
        List<Peer> peers;
        lock (_lock)
            peers = new List<Peer>(_peers.Values);
        byte[] bytes = payload.ToArray();
        int reserved = 0;
        try
        {
            for (; reserved < peers.Count; reserved++)
            {
                if (!peers[reserved].TryReserveSend(bytes.Length))
                    throw new NetException("WebSocket outbound queue is full.", NetError.Backpressure);
            }
        }
        catch
        {
            for (int i = 0; i < reserved; i++)
                peers[i].ReleaseSend(bytes.Length);
            throw;
        }
        foreach (Peer peer in peers)
            _ = TrackTask(SendFrameAsync(peer, typeId, channel, bytes), peer.Generation);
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

#if !ACACIA_BROWSER
    private async Task AcceptLoopAsync(
        System.Net.HttpListener listener,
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

            _ = TrackTask(AcceptPeerAsync(context, generation, ct), generation);
        }
    }

    private async Task AcceptPeerAsync(
        System.Net.HttpListenerContext context,
        long generation,
        CancellationToken ct)
    {
        System.Net.WebSockets.WebSocketContext wsContext;
        try
        {
            wsContext = await context.AcceptWebSocketAsync(subProtocol: null).ConfigureAwait(false);
        }
        catch
        {
            context.Response.StatusCode = 500;
            context.Response.Close();
            return;
        }

        if (!IsGenerationActive(generation))
        {
            wsContext.WebSocket.Abort();
            wsContext.WebSocket.Dispose();
            return;
        }

        var id = new ClientId((ulong)Interlocked.Increment(ref _nextServerClientId));
        var peer = new Peer(id, wsContext.WebSocket, generation, ct);
        try
        {
            await SendClientIdentityAssignmentAsync(peer, id, ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            wsContext.WebSocket.Dispose();
            return;
        }
        catch
        {
            wsContext.WebSocket.Dispose();
            return;
        }
        if (!AddPeer(peer))
        {
            await ClosePeerAsync(peer, WebSocketCloseStatus.PolicyViolation, "server capacity reached")
                .ConfigureAwait(false);
            wsContext.WebSocket.Dispose();
            return;
        }
        try
        {
            await ReceiveLoopAsync(peer, ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
        }
        catch (Exception ex)
        {
            _ = TryQueueEventForGeneration(
                kind: 2,
                conn: peer.Id,
                hasConn: true,
                reason: DisconnectReason.Error,
                detail: ex.Message,
                generation: generation);
        }
        finally
        {
            RemovePeer(peer, DisconnectReason.ClosedByPeer);
            wsContext.WebSocket.Dispose();
        }
    }

#endif

    private async Task ConnectClientAsync(
        ClientWebSocket socket,
        Uri uri,
        ClientId conn,
        long generation,
        CancellationToken ct)
    {
        Peer? peer = null;
        try
        {
            await socket.ConnectAsync(uri, ct).ConfigureAwait(false);
            peer = new Peer(conn, socket, generation, ct);
            if (!AddPeer(peer))
                throw new NetException("WebSocket peer capacity reached.", NetError.Backpressure);
            await ReceiveLoopAsync(peer, ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
        }
        catch (Exception ex)
        {
            _ = TryQueueEventForGeneration(
                kind: 2,
                conn: conn,
                hasConn: true,
                reason: DisconnectReason.Error,
                detail: ex.Message,
                generation: generation);
        }
        finally
        {
            if (peer != null)
                RemovePeer(peer, DisconnectReason.ClosedByPeer);
            lock (_lock)
            {
                if (_generation == generation && ReferenceEquals(_clientSocket, socket))
                {
                    _clientSocket = null;
                    _clientTask = null;
                    _client = false;
                    _authoritativeClientId = 0;
                }
            }
            socket.Dispose();
        }
    }

    private async Task ReceiveLoopAsync(Peer peer, CancellationToken ct)
    {
        byte[] buffer = new byte[16384];
        while (!ct.IsCancellationRequested && peer.Socket.State == WebSocketState.Open)
        {
            using var message = new MemoryStream();
            WebSocketReceiveResult result;
            do
            {
                result = await peer.Socket.ReceiveAsync(buffer, ct).ConfigureAwait(false);
                if (result.MessageType == WebSocketMessageType.Close)
                    return;
                if (message.Length > NetworkPayloadLimits.MaxApplicationPayloadBytes
                    + ManagedNetWire.HeaderSize
                    - result.Count)
                {
                    await ClosePeerAsync(peer, WebSocketCloseStatus.MessageTooBig, "frame exceeds limit")
                        .ConfigureAwait(false);
                    return;
                }
                message.Write(buffer, 0, result.Count);
            }
            while (!result.EndOfMessage);

            if (result.MessageType != WebSocketMessageType.Binary)
                continue;
            byte[] frame = message.ToArray();
            if (ManagedNetWire.HasReservedControlMetadata(frame))
            {
                if (!ManagedNetWire.TryDecodeClientIdentityAssignment(frame, out ulong assignedId)
                    || !TryApplyClientIdentityAssignment(peer, assignedId))
                {
                    await ClosePeerAsync(peer, WebSocketCloseStatus.PolicyViolation, "invalid identity assignment")
                        .ConfigureAwait(false);
                    return;
                }
                continue;
            }
            if (!ManagedNetWire.TryDecode(frame, out ulong typeId, out ChannelKind channel, out byte[] payload))
                continue;
            if (!TryEnqueueIncoming(peer, typeId, new ManagedIncoming(peer.Id, channel, payload)))
            {
                await ClosePeerAsync(peer, WebSocketCloseStatus.PolicyViolation, "inbound queue is full")
                    .ConfigureAwait(false);
                return;
            }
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

    private bool AddPeer(Peer peer)
    {
        lock (_lock)
        {
            if (!IsGenerationActiveLocked(peer.Generation) || _peers.Count >= MaxPeerCount)
                return false;
            if (_events.Count >= MaxEventCount)
            {
                _droppedEventCount++;
                return false;
            }
            _peers[peer.Id] = peer;
            _events.Enqueue(CreateEvent(kind: 0, peer.Id, hasConn: true, DisconnectReason.ClosedByPeer));
            return true;
        }
    }

    private void RemovePeer(Peer peer, DisconnectReason reason)
    {
        bool removed;
        lock (_lock)
        {
            removed = IsGenerationActiveLocked(peer.Generation)
                && _peers.TryGetValue(peer.Id, out Peer? current)
                && ReferenceEquals(current, peer)
                && _peers.Remove(peer.Id);
            if (removed)
                _ = TryQueueEventLocked(CreateEvent(kind: 1, peer.Id, hasConn: true, reason));
        }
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

    private bool TryQueueEventLocked(FfiNetEvent netEvent)
    {
        if (!_acceptQueuedWork)
            return false;
        if (_events.Count >= MaxEventCount)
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

    private bool TryEnqueueIncoming(Peer peer, ulong typeId, ManagedIncoming incoming)
    {
        lock (_lock)
        {
            if (!IsGenerationActiveLocked(peer.Generation)
                || !_peers.TryGetValue(peer.Id, out Peer? current)
                || !ReferenceEquals(current, peer))
                return false;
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
                new ManagedIncoming(from, channel, payload.ToArray()));
        }
    }

    private bool TryEnqueueIncomingLocked(ulong typeId, ManagedIncoming incoming)
    {
        if (!_inboxes.TryGetValue(typeId, out Queue<ManagedIncoming>? queue))
            return true;
        if (incoming.Payload.Length > MaxInboxPayloadBytes
            || _inboxMessageCount >= MaxInboxMessageCount
            || incoming.Payload.Length > MaxInboxPayloadBytes - _inboxPayloadBytes)
        {
            return false;
        }
        queue.Enqueue(incoming);
        _inboxMessageCount++;
        _inboxPayloadBytes += incoming.Payload.Length;
        return true;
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

    private static async Task ClosePeerAsync(Peer peer, WebSocketCloseStatus status, string reason)
    {
        try
        {
            if (peer.Socket.State == WebSocketState.Open)
                await peer.Socket.CloseAsync(status, reason, CancellationToken.None).ConfigureAwait(false);
        }
        catch
        {
        }
    }

    private async Task SendFrameAsync(Peer peer, ulong typeId, ChannelKind channel, byte[] payload)
    {
        byte[] frame = ManagedNetWire.Encode(typeId, channel, payload);
        bool acquired = false;
        try
        {
            await peer.SendLock.WaitAsync(peer.CancellationToken).ConfigureAwait(false);
            acquired = true;
            if (peer.Socket.State == WebSocketState.Open)
            {
                await peer.Socket.SendAsync(
                    frame,
                    WebSocketMessageType.Binary,
                    true,
                    peer.CancellationToken).ConfigureAwait(false);
            }
        }
        catch (OperationCanceledException) when (peer.CancellationToken.IsCancellationRequested)
        {
        }
        catch (Exception ex)
        {
            _ = TryQueueEventForGeneration(
                kind: 2,
                conn: peer.Id,
                hasConn: true,
                reason: DisconnectReason.Error,
                detail: ex.Message,
                generation: peer.Generation);
            RemovePeer(peer, DisconnectReason.Lost);
        }
        finally
        {
            if (acquired)
                peer.SendLock.Release();
            peer.ReleaseSend(payload.Length);
        }
    }

    private static async Task SendClientIdentityAssignmentAsync(
        Peer peer,
        ClientId authoritativeId,
        CancellationToken ct)
    {
        byte[] frame = ManagedNetWire.EncodeClientIdentityAssignment(authoritativeId.Raw);
        await peer.SendLock.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (peer.Socket.State != WebSocketState.Open)
                throw new WebSocketException("WebSocket closed before identity assignment.");
            await peer.Socket.SendAsync(frame, WebSocketMessageType.Binary, true, ct).ConfigureAwait(false);
        }
        finally
        {
            peer.SendLock.Release();
        }
    }

    private (long Generation, CancellationToken Token) BeginRun()
    {
        lock (_lock)
        {
            if (_cts != null)
                throw new InvalidOperationException("WebSocket backend is already active.");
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

    private static void WaitForTasks(IEnumerable<Task> tasks, int timeoutMilliseconds)
    {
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

    private sealed class Peer
    {
        public Peer(
            ClientId id,
            WebSocket socket,
            long generation,
            CancellationToken cancellationToken)
        {
            Id = id;
            Socket = socket;
            Generation = generation;
            CancellationToken = cancellationToken;
        }

        public ClientId Id { get; }
        public WebSocket Socket { get; }
        public long Generation { get; }
        public CancellationToken CancellationToken { get; }
        public SemaphoreSlim SendLock { get; } = new(1, 1);
        private readonly object _sendQueueLock = new();
        private int _pendingSendCount;
        private int _pendingSendBytes;

        public bool TryReserveSend(int payloadBytes)
        {
            lock (_sendQueueLock)
            {
                if (_pendingSendCount >= MaxPendingSendCount
                    || payloadBytes > MaxPendingSendBytes - _pendingSendBytes)
                {
                    return false;
                }
                _pendingSendCount++;
                _pendingSendBytes += payloadBytes;
                return true;
            }
        }

        public void ReleaseSend(int payloadBytes)
        {
            lock (_sendQueueLock)
            {
                _pendingSendCount--;
                _pendingSendBytes -= payloadBytes;
            }
        }
    }

    private readonly record struct ManagedIncoming(ClientId From, ChannelKind Channel, byte[] Payload);
}

internal static class ManagedNetWire
{
    private const uint Magic = 0x314E4341;
    private const byte InternalControlFlag = 0x80;
    private const byte AssignClientIdControl = 1;
    internal const int HeaderSize = 20;

    public static byte[] Encode(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        if (payload.Length > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            throw new NetException("WebSocket payload exceeds the application payload limit.", NetError.FrameTooLarge);
        byte[] frame = new byte[HeaderSize + payload.Length];
        BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(0, 4), Magic);
        frame[4] = 1;
        frame[5] = (byte)channel;
        BinaryPrimitives.WriteUInt64LittleEndian(frame.AsSpan(8, 8), typeId);
        BinaryPrimitives.WriteInt32LittleEndian(frame.AsSpan(16, 4), payload.Length);
        payload.CopyTo(frame.AsSpan(HeaderSize));
        return frame;
    }

    public static byte[] EncodeClientIdentityAssignment(ulong authoritativeId)
    {
        if (authoritativeId == 0)
            throw new ArgumentOutOfRangeException(nameof(authoritativeId));
        byte[] frame = new byte[HeaderSize + sizeof(ulong)];
        BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(0, 4), Magic);
        frame[4] = 1;
        frame[5] = (byte)ChannelKind.ReliableOrdered;
        frame[6] = InternalControlFlag;
        frame[7] = AssignClientIdControl;
        BinaryPrimitives.WriteInt32LittleEndian(frame.AsSpan(16, 4), sizeof(ulong));
        BinaryPrimitives.WriteUInt64LittleEndian(frame.AsSpan(HeaderSize, sizeof(ulong)), authoritativeId);
        return frame;
    }

    public static bool HasReservedControlMetadata(ReadOnlySpan<byte> frame) =>
        frame.Length >= 8 && (frame[6] != 0 || frame[7] != 0);

    public static bool TryDecodeClientIdentityAssignment(
        ReadOnlySpan<byte> frame,
        out ulong authoritativeId)
    {
        authoritativeId = 0;
        if (frame.Length != HeaderSize + sizeof(ulong))
            return false;
        if (BinaryPrimitives.ReadUInt32LittleEndian(frame[..4]) != Magic || frame[4] != 1)
            return false;
        if (frame[5] != (byte)ChannelKind.ReliableOrdered
            || frame[6] != InternalControlFlag
            || frame[7] != AssignClientIdControl)
        {
            return false;
        }
        if (BinaryPrimitives.ReadUInt64LittleEndian(frame.Slice(8, 8)) != 0
            || BinaryPrimitives.ReadInt32LittleEndian(frame.Slice(16, 4)) != sizeof(ulong))
        {
            return false;
        }
        authoritativeId = BinaryPrimitives.ReadUInt64LittleEndian(
            frame.Slice(HeaderSize, sizeof(ulong)));
        return authoritativeId != 0;
    }

    public static bool TryDecode(
        ReadOnlySpan<byte> frame,
        out ulong typeId,
        out ChannelKind channel,
        out byte[] payload)
    {
        typeId = 0;
        channel = ChannelKind.ReliableOrdered;
        payload = Array.Empty<byte>();
        if (frame.Length < HeaderSize
            || frame.Length > HeaderSize + NetworkPayloadLimits.MaxApplicationPayloadBytes)
            return false;
        if (BinaryPrimitives.ReadUInt32LittleEndian(frame[..4]) != Magic)
            return false;
        if (frame[4] != 1)
            return false;
        if (frame[6] != 0 || frame[7] != 0)
            return false;
        int payloadLen = BinaryPrimitives.ReadInt32LittleEndian(frame.Slice(16, 4));
        if (payloadLen < 0 || payloadLen != frame.Length - HeaderSize)
            return false;
        typeId = BinaryPrimitives.ReadUInt64LittleEndian(frame.Slice(8, 8));
        channel = (ChannelKind)frame[5];
        payload = frame.Slice(HeaderSize, payloadLen).ToArray();
        return true;
    }
}
