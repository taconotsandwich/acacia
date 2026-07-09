using System.Buffers.Binary;
using System.Collections.Generic;
using System.Net.WebSockets;
using System.Threading;

namespace Acacia.Engine;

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
    int DrainInbox(
        ulong typeId,
        FfiRawIncoming[] records,
        int recordCapacity,
        byte[] payloadBuffer,
        int payloadCapacity,
        out int payloadUsed);
    ClientId LocalClientId { get; }
}

internal sealed class NativeNetBackend : INetBackend
{
    public NetworkTransportKind Kind => NetworkTransportKind.Quic;

    public void Tick()
    {
    }

    public void Listen(NetworkServerOptions options)
    {
        ValidateServerOptions(options, NetworkTransportKind.Quic);
        string host = string.IsNullOrWhiteSpace(options.Host) ? "[::]" : options.Host.Trim();
        string addr = $"{host}:{options.Port}";
        byte[] utf8 = RuntimeReferenceGuards.GetUtf8Bytes(addr, nameof(options));
        unsafe
        {
            fixed (byte* ptr = utf8)
            {
                uint status = NativeMethods.acacia_net_listen((IntPtr)ptr, utf8.Length);
                NetStatus.ThrowIfError(status, "acacia_net_listen");
            }
        }
    }

    public ClientId Connect(NetworkClientOptions options)
    {
        ArgumentNullException.ThrowIfNull(options);
        if (options.Endpoint.Transport != NetworkTransportKind.Quic)
            throw new ArgumentException("Native QUIC backend requires a QUIC endpoint.", nameof(options));
        byte[] utf8 = RuntimeReferenceGuards.GetUtf8Bytes(options.Endpoint.Address, nameof(options));
        unsafe
        {
            ulong outConn = 0;
            fixed (byte* ptr = utf8)
            {
                uint status = NativeMethods.acacia_net_connect((IntPtr)ptr, utf8.Length, (IntPtr)(&outConn));
                NetStatus.ThrowIfError(status, "acacia_net_connect");
            }
            return new ClientId(outConn);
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

internal sealed class ManagedWebSocketNetBackend : INetBackend
{
    private const int ServerConnectionId = 1;
    private readonly object _lock = new();
    private readonly Dictionary<ulong, ChannelKind> _sendTypes = new();
    private readonly Dictionary<ulong, Queue<ManagedIncoming>> _inboxes = new();
    private readonly Queue<FfiNetEvent> _events = new();
    private readonly Dictionary<ClientId, Peer> _peers = new();
    private CancellationTokenSource? _cts;
    private ClientWebSocket? _clientSocket;
    private Task? _clientTask;
    private long _nextServerClientId;
    private bool _client;

#if !ACACIA_BROWSER
    private System.Net.HttpListener? _listener;
    private Task? _acceptTask;
#endif

    public NetworkTransportKind Kind => NetworkTransportKind.WebSocket;

    public ClientId LocalClientId
    {
        get
        {
            lock (_lock)
                return _client ? new ClientId(ServerConnectionId) : ClientId.None;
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

        _cts ??= new CancellationTokenSource();
        var listener = new System.Net.HttpListener();
        listener.Prefixes.Add(prefix);
        listener.Start();
        _listener = listener;
        _acceptTask = AcceptLoopAsync(listener, _cts.Token);
#endif
    }

    public ClientId Connect(NetworkClientOptions options)
    {
        ArgumentNullException.ThrowIfNull(options);
        if (options.Endpoint.Transport != NetworkTransportKind.WebSocket)
            throw new ArgumentException("WebSocket backend requires a WebSocket endpoint.", nameof(options));
        if (_clientSocket != null)
            throw new InvalidOperationException("WebSocket client is already active.");

        _cts ??= new CancellationTokenSource();
        _client = true;
        var socket = new ClientWebSocket();
        _clientSocket = socket;
        var conn = new ClientId(ServerConnectionId);
        _clientTask = ConnectClientAsync(socket, options.Endpoint.ToUri(), conn, _cts.Token);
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

        _ = ClosePeerAsync(peer, WebSocketCloseStatus.NormalClosure, "disconnect");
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
        CancellationTokenSource? cts = _cts;
        cts?.Cancel();

        List<Peer> peers;
        lock (_lock)
        {
            peers = new List<Peer>(_peers.Values);
            _peers.Clear();
        }

        foreach (Peer peer in peers)
            _ = ClosePeerAsync(peer, WebSocketCloseStatus.NormalClosure, "stop");

#if !ACACIA_BROWSER
        try { _listener?.Stop(); } catch { }
        _listener?.Close();
        _listener = null;
#endif
        _clientSocket?.Dispose();
        _clientSocket = null;
        _client = false;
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
        Peer peer;
        lock (_lock)
        {
            if (!_peers.TryGetValue(target, out Peer? found))
                throw new NetException("Target connection is not active.", NetError.NotConnected);
            peer = found;
        }
        _ = SendFrameAsync(peer, typeId, channel, payload.ToArray());
    }

    public void BroadcastBytes(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        List<Peer> peers;
        lock (_lock)
            peers = new List<Peer>(_peers.Values);
        byte[] bytes = payload.ToArray();
        foreach (Peer peer in peers)
            _ = SendFrameAsync(peer, typeId, channel, bytes);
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
        _cts?.Dispose();
        _cts = null;
    }

#if !ACACIA_BROWSER
    private async Task AcceptLoopAsync(System.Net.HttpListener listener, CancellationToken ct)
    {
        while (!ct.IsCancellationRequested)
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

            if (!context.Request.IsWebSocketRequest)
            {
                context.Response.StatusCode = 426;
                context.Response.Close();
                continue;
            }

            _ = AcceptPeerAsync(context, ct);
        }
    }

    private async Task AcceptPeerAsync(System.Net.HttpListenerContext context, CancellationToken ct)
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

        var id = new ClientId((ulong)Interlocked.Increment(ref _nextServerClientId));
        var peer = new Peer(id, wsContext.WebSocket);
        AddPeer(peer);
        try
        {
            await ReceiveLoopAsync(peer, ct).ConfigureAwait(false);
        }
        finally
        {
            RemovePeer(peer.Id, DisconnectReason.ClosedByPeer);
            wsContext.WebSocket.Dispose();
        }
    }

#endif

    private async Task ConnectClientAsync(ClientWebSocket socket, Uri uri, ClientId conn, CancellationToken ct)
    {
        try
        {
            await socket.ConnectAsync(uri, ct).ConfigureAwait(false);
            var peer = new Peer(conn, socket);
            AddPeer(peer);
            await ReceiveLoopAsync(peer, ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException)
        {
        }
        catch
        {
            QueueEvent(kind: 2, conn: conn, hasConn: true, reason: DisconnectReason.Error);
        }
        finally
        {
            RemovePeer(conn, DisconnectReason.ClosedByPeer);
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
                message.Write(buffer, 0, result.Count);
            }
            while (!result.EndOfMessage);

            if (result.MessageType != WebSocketMessageType.Binary)
                continue;
            if (!ManagedNetWire.TryDecode(message.ToArray(), out ulong typeId, out ChannelKind channel, out byte[] payload))
                continue;
            EnqueueIncoming(typeId, new ManagedIncoming(peer.Id, channel, payload));
        }
    }

    private void AddPeer(Peer peer)
    {
        lock (_lock)
        {
            _peers[peer.Id] = peer;
            _events.Enqueue(CreateEvent(kind: 0, peer.Id, hasConn: true, DisconnectReason.ClosedByPeer));
        }
    }

    private void RemovePeer(ClientId conn, DisconnectReason reason)
    {
        bool removed;
        lock (_lock)
        {
            removed = _peers.Remove(conn);
            if (removed)
                _events.Enqueue(CreateEvent(kind: 1, conn, hasConn: true, reason));
        }
    }

    private void QueueEvent(byte kind, ClientId conn, bool hasConn, DisconnectReason reason)
    {
        lock (_lock)
            _events.Enqueue(CreateEvent(kind, conn, hasConn, reason));
    }

    private static FfiNetEvent CreateEvent(byte kind, ClientId conn, bool hasConn, DisconnectReason reason)
    {
        return new FfiNetEvent
        {
            Kind = kind,
            HasConn = hasConn ? (byte)1 : (byte)0,
            DisconnectReason = EncodeDisconnect(reason),
            Conn = conn.Raw,
        };
    }

    private void EnqueueIncoming(ulong typeId, ManagedIncoming incoming)
    {
        lock (_lock)
        {
            if (_inboxes.TryGetValue(typeId, out Queue<ManagedIncoming>? queue))
                queue.Enqueue(incoming);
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
        await peer.SendLock.WaitAsync().ConfigureAwait(false);
        try
        {
            if (peer.Socket.State == WebSocketState.Open)
                await peer.Socket.SendAsync(frame, WebSocketMessageType.Binary, true, CancellationToken.None).ConfigureAwait(false);
        }
        catch
        {
            RemovePeer(peer.Id, DisconnectReason.Lost);
        }
        finally
        {
            peer.SendLock.Release();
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
        public Peer(ClientId id, WebSocket socket)
        {
            Id = id;
            Socket = socket;
        }

        public ClientId Id { get; }
        public WebSocket Socket { get; }
        public SemaphoreSlim SendLock { get; } = new(1, 1);
    }

    private readonly record struct ManagedIncoming(ClientId From, ChannelKind Channel, byte[] Payload);
}

internal static class ManagedNetWire
{
    private const uint Magic = 0x314E4341;
    private const int HeaderSize = 20;

    public static byte[] Encode(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        byte[] frame = new byte[HeaderSize + payload.Length];
        BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(0, 4), Magic);
        frame[4] = 1;
        frame[5] = (byte)channel;
        BinaryPrimitives.WriteUInt64LittleEndian(frame.AsSpan(8, 8), typeId);
        BinaryPrimitives.WriteInt32LittleEndian(frame.AsSpan(16, 4), payload.Length);
        payload.CopyTo(frame.AsSpan(HeaderSize));
        return frame;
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
        if (frame.Length < HeaderSize)
            return false;
        if (BinaryPrimitives.ReadUInt32LittleEndian(frame[..4]) != Magic)
            return false;
        if (frame[4] != 1)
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
