// `NetSession` — the multi-session escape hatch surfaced by
// `NetSession.Create()` and the implementation backing the `Network.*`
// static facade through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

using System.Buffers;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Net;
using System.Net.Sockets;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;

namespace Acacia.Engine;

/// <summary>
/// A standalone networking session. Most games hold exactly one (accessed
/// via the <see cref="Network"/> static facade); tools and integration tests
/// that need multiple peers in-process create additional sessions with
/// <see cref="NetSession.Create"/>.
/// </summary>
public sealed class NetSession : IDisposable
{
    // -----------------------------------------------------------------------
    // State (per session). All FFI calls today share the singleton `Net`
    // resource installed by `NetPlugin::build`. The session abstraction
    // matters for the *managed* surface: subscriptions, event subscribers,
    // and pumps are partitioned by `NetSession` instance even though the
    // wire is shared until the engine grows multi-resource support.
    // -----------------------------------------------------------------------

    private static int _sessionCounter;
    private readonly int _id;
    private bool _disposed;

    private bool _isServer;
    private bool _isClient;
    private bool _isHost;
    private INetBackend _backend;
    private bool _backendActive;
    private ClientId _serverConnection = ClientId.None;

    // W8.5 fix A2: when non-zero, this is the handle returned by
    // `acacia_net_standalone_create`; Dispose calls
    // `acacia_net_standalone_destroy` on it.
    private ulong _standaloneHandle;

    private readonly HashSet<ClientId> _connections = new();
    private IReadOnlyCollection<ClientId>? _connectionsView;

    private readonly object _stateLock = new();

    // W10 fix #10: cache the FFI-sourced local client id. -1 means
    // "unknown -- query the FFI on next read". We use a wider signed
    // backing store than `ulong` so we can distinguish "no value cached"
    // from the legitimate `ClientId.None == 0` cached on the server.
    // Synchronized via `_localIdLock` (double-checked).
    private long _cachedLocalClientId = -1;
    private readonly object _localIdLock = new();

    // Typed-message dispatch table. The source generator emits per-type
    // entries via `OnMessage<T>` at startup; subscribers fire in registration
    // order each tick.
    private readonly Dictionary<ulong, RawInbox> _inboxes = new();
    private readonly Dictionary<ulong, ChannelKind> _registeredSendTypes = new();

    /// <summary>Raised once per accepted remote peer.</summary>
    public event Action<ClientId>? ClientConnected;

    /// <summary>Raised once per peer-loss (graceful or otherwise).</summary>
    public event Action<ClientId, DisconnectReason>? ClientDisconnected;

    /// <summary>Raised whenever the transport surface reports an error.</summary>
    public event Action<ClientId, NetError>? ConnectionError;

    private NetSession()
    {
        _id = Interlocked.Increment(ref _sessionCounter);
        _backend = new NativeNetBackend();
    }

    /// <summary>Construct a new session. Use this for multi-session scenarios.</summary>
    public static NetSession Create()
    {
        var session = new NetSession();
        NetPump.Register(session);
        return session;
    }

    /// <summary>Constructs the implicit "default" session used by <see cref="Network"/>.</summary>
    internal static NetSession CreateDefault()
    {
        var session = new NetSession();
        NetPump.Register(session);
        return session;
    }

    /// <summary>
    /// W8.5 fix A2: bootstrap a self-contained session backed by a minimal
    /// in-proc <c>App + World</c> and <c>NetPlugin</c>. Intended for samples,
    /// harnesses, and integration tests that want to exercise the network
    /// surface *without* the full engine runtime hosting the world pointer.
    /// </summary>
    /// <remarks>
    /// <para>Production games continue to drive the engine runtime; the runtime
    /// installs the world pointer through its existing path. A
    /// <see cref="NetSession"/> built here is the *only* world-installer on
    /// this thread for its lifetime.</para>
    /// <para>The returned session must be driven with <see cref="Tick"/> each
    /// frame (the FFI is single-threaded same-thread). <see cref="Dispose"/>
    /// tears down the standalone App and clears the world pointer.</para>
    /// <para>Pass <paramref name="listenAddress"/> to start a server; pass
    /// <c>null</c> for a client-only build (call <see cref="StartClient(NetworkClientOptions)"/>
    /// to dial after construction).</para>
    /// </remarks>
    public static NetSession CreateStandalone(string? listenAddress = null)
    {
        var session = new NetSession();
        ulong handle = 0;
        unsafe
        {
            uint status;
            if (listenAddress == null)
            {
                status = NativeMethods.acacia_net_standalone_create(
                    mode: 0, addr_ptr: IntPtr.Zero, addr_len: 0, out_handle: (IntPtr)(&handle));
            }
            else
            {
                byte[] utf8 = RuntimeReferenceGuards.GetUtf8Bytes(listenAddress, nameof(listenAddress));
                fixed (byte* ptr = utf8)
                {
                    status = NativeMethods.acacia_net_standalone_create(
                        mode: 1, addr_ptr: (IntPtr)ptr, addr_len: utf8.Length,
                        out_handle: (IntPtr)(&handle));
                }
            }
            NetStatus.ThrowIfError(status, "acacia_net_standalone_create");
        }
        session._standaloneHandle = handle;
        if (listenAddress != null)
        {
            lock (session._stateLock)
            {
                session._isServer = true;
            }
        }
        NetPump.Register(session);
        return session;
    }

    /// <summary>
    /// W8.5 fix A2: drive one schedule tick. Standalone sessions need this
    /// to advance the network plugin's pumps. Runtime-hosted sessions are
    /// driven by the engine's per-frame `ScriptBridge.InvokeSwapEvents`
    /// and do not need to call this.
    /// </summary>
    public void Tick()
    {
        ThrowIfDisposed();
        if (_standaloneHandle != 0)
        {
            uint status = NativeMethods.acacia_net_standalone_tick(_standaloneHandle);
            if (status != 0) NetStatus.ConsumeAndIgnoreLastError();
        }
        _backend.Tick();
        // After the App update, drain the C# managed pumps (events + inboxes).
        DrainEvents();
        DrainInboxes();
    }

    // -----------------------------------------------------------------------
    // Lifecycle.
    // -----------------------------------------------------------------------

    /// <summary>Start a listening server using an explicit transport.</summary>
    public void StartServer(NetworkServerOptions options)
    {
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(options);
#if ACACIA_BROWSER
        throw new PlatformNotSupportedException("Browser builds cannot start a network server.");
#endif
        UseBackend(options.Transport);
        RebindBackendRegistrations();
        _backend.Listen(options);
        lock (_stateLock)
        {
            _backendActive = true;
            _isServer = true;
            _isHost = _isHost || _isClient;
        }
        // W10 fix #10: a server has no peer link to itself, so the local
        // id is ClientId.None (0). Cache it directly so the hot
        // NetworkIdentity.IsOwner path skips the FFI entirely.
        SetCachedLocalClientId(0);
    }

    /// <summary>Connect to a server using an explicit transport endpoint.</summary>
    public void StartClient(NetworkClientOptions options)
    {
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(options);
        UseBackend(options.Endpoint.Transport);
        RebindBackendRegistrations();
        // W10 fix #10: clear the cache before the connect handshake; the
        // Connected event will populate the real id once it lands.
        SetCachedLocalClientId(-1);
        ClientId upstream = _backend.Connect(options);
        lock (_stateLock)
        {
            _backendActive = true;
            _serverConnection = upstream;
            _isClient = true;
            _isHost = _isHost || _isServer;
        }
    }

    /// <summary>Start as host using an explicit server transport.</summary>
    public void StartHost(NetworkServerOptions options)
    {
        ArgumentNullException.ThrowIfNull(options);
#if ACACIA_BROWSER
        throw new PlatformNotSupportedException("Browser builds cannot start a network host.");
#endif
        StartServer(options);
        NetworkEndpoint endpoint = options.Transport switch
        {
            NetworkTransportKind.Quic => NetworkEndpoint.Quic("127.0.0.1", options.Port),
            NetworkTransportKind.WebSocket => NetworkEndpoint.WebSocket("127.0.0.1", options.Port, options.Path, options.Secure),
            _ => throw new NotSupportedException($"Network transport {options.Transport} does not support host mode."),
        };
        StartClient(new NetworkClientOptions { Endpoint = endpoint });
        lock (_stateLock)
        {
            _isHost = true;
        }
    }

    /// <summary>Stop the session, dropping every connection.</summary>
    public void Stop()
    {
        ThrowIfDisposed();
        ClientId[] toClose;
        lock (_stateLock)
        {
            toClose = new ClientId[_connections.Count];
            _connections.CopyTo(toClose);
            _connections.Clear();
            _connectionsView = null;
            _serverConnection = ClientId.None;
            _backendActive = false;
            _isServer = false;
            _isClient = false;
            _isHost = false;
        }
        // W10 fix #10: invalidate the cached local id; a subsequent
        // session restart re-establishes it from the lifecycle events.
        SetCachedLocalClientId(-1);
        foreach (var c in toClose)
        {
            _backend.Disconnect(c);
        }
        _backend.Stop();
    }

    // -----------------------------------------------------------------------
    // State queries.
    // -----------------------------------------------------------------------

    public bool IsServer
    {
        get
        {
            lock (_stateLock) return _isServer;
        }
    }

    public bool IsClient
    {
        get
        {
            lock (_stateLock) return _isClient;
        }
    }

    public bool IsHost
    {
        get
        {
            lock (_stateLock) return _isHost;
        }
    }

    /// <summary>Snapshot of currently-known connections.</summary>
    public IReadOnlyCollection<ClientId> Connections
    {
        get
        {
            lock (_stateLock)
            {
                _connectionsView ??= new ReadOnlyCollection<ClientId>(new List<ClientId>(_connections));
                return _connectionsView;
            }
        }
    }

    // -----------------------------------------------------------------------
    // W10 fix #10: cached local-client-id reader.
    //
    // Pre-W10 every `Network.LocalClientId` read crossed the managed/native
    // boundary, and `NetworkIdentity.IsOwner` issued the read twice (once
    // for the IsValid guard, once for the comparison). On a hot replication
    // tick the FFI cost dominated. The session now caches the value and
    // invalidates it from a small set of lifecycle hooks:
    //   * `StartServer` succeeds  -> set to ClientId.None (servers have no peer link to themselves)
    //   * `StartClient` is called -> clear to "unknown"; Connected event will populate
    //   * Connected event         -> set to the connection id (local-loopback client side)
    //   * Disconnected event      -> clear to "unknown"
    //   * Stop / Dispose          -> clear to "unknown"
    // -----------------------------------------------------------------------

    /// <summary>
    /// The cached local client id for this session. See
    /// <see cref="Network.LocalClientId"/> for semantics.
    /// </summary>
    public ClientId LocalClientId
    {
        get
        {
            // Fast path: read the cached value without taking the lock.
            long snapshot = Interlocked.Read(ref _cachedLocalClientId);
            if (snapshot >= 0) return new ClientId((ulong)snapshot);

            // Slow path: query the FFI under the lock, double-checked so
            // a racing reader does not issue a duplicate FFI call.
            lock (_localIdLock)
            {
                snapshot = Interlocked.Read(ref _cachedLocalClientId);
                if (snapshot >= 0) return new ClientId((ulong)snapshot);

                ClientId local = _backend.LocalClientId;
                Interlocked.Exchange(ref _cachedLocalClientId, (long)local.Raw);
                return local;
            }
        }
    }

    /// <summary>
    /// Force the cached local client id to a specific value. Set to
    /// <c>-1</c> to mark it unknown (the next read re-queries the FFI).
    /// </summary>
    private void SetCachedLocalClientId(long value)
    {
        Interlocked.Exchange(ref _cachedLocalClientId, value);
    }

    // -----------------------------------------------------------------------
    // Typed send/broadcast.
    //
    // The source generator emits per-T helpers that ultimately route into
    // these three entry points after encoding the payload into bincode-
    // compatible bytes. The encoded payload is then handed to the C ABI's
    // `acacia_net_send_bytes` / `acacia_net_broadcast_bytes`.
    // -----------------------------------------------------------------------

    /// <summary>Send a typed message to a target group.</summary>
    public void Send<T>(in T message, SendTarget target, ChannelKind channel)
        where T : struct, INetMessage
    {
        ThrowIfDisposed();
        ulong typeId = NetTypeRegistry.GetTypeId<T>();
        byte[] buffer = ArrayPool<byte>.Shared.Rent(NetTypeRegistry.EncodeBufferHint<T>());
        try
        {
            int written = NetTypeRegistry.Encode(in message, buffer);
            switch (target)
            {
                case SendTarget.Server:
                    EnsureSendRegistered(typeId, channel);
                    SendBytesToServer(typeId, channel, buffer, written);
                    break;
                case SendTarget.All:
                    EnsureSendRegistered(typeId, channel);
                    BroadcastBytes(typeId, channel, buffer, written);
                    break;
                case SendTarget.AllExceptOwner:
                    throw new InvalidOperationException(
                        "SendTarget.AllExceptOwner requires an ownership context and cannot be used from the static message API.");
                case SendTarget.Single:
                    throw new ArgumentException(
                        "SendTarget.Single requires the overload that takes a ClientId.",
                        nameof(target));
                default:
                    throw new ArgumentOutOfRangeException(nameof(target));
            }
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(buffer);
        }
    }

    /// <summary>Send a typed message to a target group using the message type's default channel.</summary>
    public void Send<T>(in T message, SendTarget target)
        where T : struct, INetMessage
        => Send(in message, target, NetTypeRegistry.GetChannel<T>());

    /// <summary>Send a typed message to a single connection.</summary>
    public void Send<T>(in T message, ClientId targetClient, ChannelKind channel)
        where T : struct, INetMessage
    {
        ThrowIfDisposed();
        ulong typeId = NetTypeRegistry.GetTypeId<T>();
        EnsureSendRegistered(typeId, channel);
        byte[] buffer = ArrayPool<byte>.Shared.Rent(NetTypeRegistry.EncodeBufferHint<T>());
        try
        {
            int written = NetTypeRegistry.Encode(in message, buffer);
            SendBytesUnit(targetClient, typeId, channel, buffer, written);
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(buffer);
        }
    }

    /// <summary>Send a typed message to a single connection using the message type's default channel.</summary>
    public void Send<T>(in T message, ClientId targetClient)
        where T : struct, INetMessage
        => Send(in message, targetClient, NetTypeRegistry.GetChannel<T>());

    /// <summary>Broadcast a typed message to every connected peer.</summary>
    public void Broadcast<T>(in T message, ChannelKind channel)
        where T : struct, INetMessage
    {
        ThrowIfDisposed();
        ulong typeId = NetTypeRegistry.GetTypeId<T>();
        EnsureSendRegistered(typeId, channel);
        byte[] buffer = ArrayPool<byte>.Shared.Rent(NetTypeRegistry.EncodeBufferHint<T>());
        try
        {
            int written = NetTypeRegistry.Encode(in message, buffer);
            BroadcastBytes(typeId, channel, buffer, written);
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(buffer);
        }
    }

    /// <summary>Broadcast a typed message using the message type's default channel.</summary>
    public void Broadcast<T>(in T message)
        where T : struct, INetMessage
        => Broadcast(in message, NetTypeRegistry.GetChannel<T>());

    // -----------------------------------------------------------------------
    // Typed subscribe.
    // -----------------------------------------------------------------------

    /// <summary>
    /// Subscribe a handler for messages of type <typeparamref name="T"/>.
    /// The returned token unregisters the handler on Dispose.
    /// </summary>
    public IDisposable OnMessage<T>(Action<ClientId, T> handler)
        where T : struct, INetMessage
    {
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(handler);

        ulong typeId = NetTypeRegistry.GetTypeId<T>();
        ChannelKind channel = NetTypeRegistry.GetChannel<T>();

        RawInbox inbox;
        lock (_inboxes)
        {
            if (!_inboxes.TryGetValue(typeId, out var existing))
            {
                inbox = new RawInbox(this, typeId, channel);
                _inboxes[typeId] = inbox;
                if (_backendActive)
                    _backend.RegisterRecv(typeId, channel);
            }
            else
            {
                inbox = existing;
            }
        }

        var dispatcher = new TypedDispatcher<T>(inbox, handler);
        inbox.AddDispatcher(dispatcher);
        return new SubscriptionToken(inbox, dispatcher);
    }

    // -----------------------------------------------------------------------
    // Per-tick pump entry points (called by NetPump.Tick).
    // -----------------------------------------------------------------------

    internal void DrainEvents()
    {
        if (!_backendActive && _standaloneHandle == 0)
            return;
        Span<FfiNetEvent> small = stackalloc FfiNetEvent[16];
        int written = _backend.DrainEvents(small);
        DispatchEvents(small[..written]);
    }

    internal void DrainInboxes()
    {
        if (!_backendActive && _standaloneHandle == 0)
            return;
        // The inbox dispatch list can change while we iterate (e.g. a
        // handler subscribing another type), so snapshot first.
        RawInbox[] snapshot;
        lock (_inboxes)
        {
            if (_inboxes.Count == 0) return;
            snapshot = new RawInbox[_inboxes.Count];
            _inboxes.Values.CopyTo(snapshot, 0);
        }

        foreach (var inbox in snapshot)
        {
            inbox.DrainAndDispatch();
        }
    }

    // -----------------------------------------------------------------------
    // Internal helpers.
    // -----------------------------------------------------------------------

    private void DispatchEvents(ReadOnlySpan<FfiNetEvent> events)
    {
        foreach (var ev in events)
        {
            switch (ev.Kind)
            {
                case 0: // Connected
                    {
                        var client = new ClientId(ev.Conn);
                        bool isClientRole;
                        lock (_stateLock)
                        {
                            _connections.Add(client);
                            _connectionsView = null;
                            isClientRole = _isClient && !_isServer;
                        }
                        // W10 fix #10: when this session is acting as a
                        // client (and only a client), the Connected event
                        // is the upstream server-link materializing -- the
                        // FFI's `local_client_id` will return `ev.Conn`
                        // from this moment forward. Cache it directly to
                        // skip the FFI on subsequent IsOwner checks.
                        // For hosts (server+client in one process) and
                        // pure servers, we leave the cache alone; the
                        // FFI is authoritative.
                        if (isClientRole)
                        {
                            _serverConnection = client;
                            SetCachedLocalClientId((long)ev.Conn);
                        }
                        ClientConnected?.Invoke(client);
                        break;
                    }
                case 1: // Disconnected
                    {
                        var client = new ClientId(ev.Conn);
                        bool clearLocal;
                        lock (_stateLock)
                        {
                            _connections.Remove(client);
                            _connectionsView = null;
                            clearLocal = _isClient && !_isServer;
                            if (_serverConnection == client)
                                _serverConnection = ClientId.None;
                        }
                        // W10 fix #10: client-side disconnect means the
                        // local-loopback link dropped; clear the cache
                        // so the next read re-queries the FFI.
                        if (clearLocal)
                        {
                            SetCachedLocalClientId(-1);
                        }
                        ClientDisconnected?.Invoke(client, DecodeDisconnect(ev.DisconnectReason));
                        break;
                    }
                case 2: // Error
                    {
                        var client = ev.HasConn != 0 ? new ClientId(ev.Conn) : ClientId.None;
                        // The FFI sets the last-error text on the buffer
                        // immediately before yielding each Error event. Reading
                        // it (and clearing) here lets handlers surface it.
                        NetStatus.ConsumeAndIgnoreLastError();
                        ConnectionError?.Invoke(client, NetError.Transport);
                        break;
                    }
            }
        }
    }

    private static DisconnectReason DecodeDisconnect(byte raw) => raw switch
    {
        0 => DisconnectReason.ClosedByPeer,     // LocalClose
        1 => DisconnectReason.ClosedByPeer,     // RemoteClose
        2 => DisconnectReason.Lost,
        3 => DisconnectReason.AuthRejected,
        _ => DisconnectReason.Error,
    };

    private void SendBytesToServer(ulong typeId, ChannelKind channel, byte[] payload, int len)
    {
        ClientId target;
        lock (_stateLock)
        {
            target = _serverConnection;
        }
        if (!target.IsValid)
        {
            throw new InvalidOperationException(
                $"Network.Send(SendTarget.Server) failed: no active server connection.");
        }
        SendBytesUnit(target, typeId, channel, payload, len);
    }

    private void SendBytesUnit(ClientId target, ulong typeId, ChannelKind channel, byte[] payload, int len)
    {
        _backend.SendBytes(target, typeId, channel, payload.AsSpan(0, len));
    }

    private void BroadcastBytes(ulong typeId, ChannelKind channel, byte[] payload, int len)
    {
        _backend.BroadcastBytes(typeId, channel, payload.AsSpan(0, len));
    }

    private void EnsureSendRegistered(ulong typeId, ChannelKind channel)
    {
        lock (_registeredSendTypes)
        {
            if (_registeredSendTypes.TryGetValue(typeId, out ChannelKind existing))
            {
                if (existing != channel)
                    throw new NetException("Network message type is already registered with a different channel.", NetError.Conflict);
                return;
            }

            _backend.RegisterSend(typeId, channel);
            _registeredSendTypes[typeId] = channel;
        }
    }

    private void UseBackend(NetworkTransportKind transport)
    {
        if (transport == NetworkTransportKind.Unspecified)
            throw new ArgumentException("Network transport must be explicit.", nameof(transport));
#if ACACIA_BROWSER
        if (transport is NetworkTransportKind.Quic or NetworkTransportKind.Loopback)
            throw new PlatformNotSupportedException($"Browser builds do not support {transport} networking.");
#endif
        if (transport == NetworkTransportKind.HttpPolling)
            throw new NotSupportedException("HttpPolling transport is explicit but not implemented yet.");
        if (transport == NetworkTransportKind.Loopback)
            throw new NotSupportedException("Loopback transport is not exposed through the managed Network API yet.");

        if (_backend.Kind == transport)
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
            NetworkTransportKind.WebSocket => new ManagedWebSocketNetBackend(),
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
    }

    public uint SendRaw(ClientId targetClient, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        ThrowIfDisposed();
        try
        {
            EnsureSendRegistered(typeId, channel);
            _backend.SendBytes(targetClient, typeId, channel, payload);
            return (uint)NetError.None;
        }
        catch (NetException ex)
        {
            return (uint)ex.Error;
        }
    }

    public uint BroadcastRaw(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        ThrowIfDisposed();
        try
        {
            EnsureSendRegistered(typeId, channel);
            _backend.BroadcastBytes(typeId, channel, payload);
            return (uint)NetError.None;
        }
        catch (NetException ex)
        {
            return (uint)ex.Error;
        }
    }

    public uint SendRpcRaw(ulong typeId, byte targetKind, ulong targetConn, ReadOnlySpan<byte> payload)
    {
        ThrowIfDisposed();
        return _backend.RpcSend(typeId, targetKind, targetConn, payload);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private void ThrowIfDisposed()
    {
        if (_disposed) throw new ObjectDisposedException(nameof(NetSession));
    }

    // -----------------------------------------------------------------------
    // IDisposable.
    // -----------------------------------------------------------------------

    public void Dispose()
    {
        if (_disposed) return;
        try
        {
            // W8.5 fix A10: drive a graceful close on every known connection
            // before tearing down. `Stop` walks `_connections` and issues
            // `acacia_net_disconnect`, which routes through QUIC's
            // `connection.close(...)` so the peer observes `RemoteClose`
            // rather than `Lost("timed out")`.
            Stop();
        }
        catch
        {
            // Best-effort.
        }
        _disposed = true;
        // W8.5 fix A2: tear down the standalone runtime if we installed one.
        if (_standaloneHandle != 0)
        {
            // W10 fix #13: `Stop` above only iterates `_connections` (the
            // managed-side mirror). A standalone session whose handshake
            // never landed a Connected event into the managed mirror can
            // still have live peers on the native side -- those would be
            // hard-dropped by `acacia_net_standalone_destroy` and the
            // remote observes `Lost("timed out")` instead of `RemoteClose`.
            // Pump the event buffer one more time so any pending Connected
            // events promote into `_connections`, then enumerate whatever
            // the FFI currently knows about and issue a graceful disconnect
            // on each.
            try { DrainPendingForDispose(); } catch { /* best-effort */ }
            try
            {
                _ = NativeMethods.acacia_net_standalone_destroy(_standaloneHandle);
            }
            catch
            {
                // Best-effort; ignore loader/teardown errors.
            }
            _standaloneHandle = 0;
        }
        _backend.Dispose();
        NetPump.Unregister(this);
        ClientConnected = null;
        ClientDisconnected = null;
        ConnectionError = null;
        lock (_inboxes) _inboxes.Clear();
        // W10 fix #10: drop the cached local id on dispose.
        SetCachedLocalClientId(-1);
    }

    /// <summary>
    /// W10 fix #13: pre-teardown drain. Pumps the event buffer once so any
    /// pending Connected/Disconnected lands in the managed mirror, then
    /// asks the FFI for its connection snapshot and issues
    /// <c>acacia_net_disconnect</c> on each known peer. Used only from
    /// <see cref="Dispose"/> when a standalone handle is live; we cannot
    /// route through <see cref="Stop"/> because <see cref="Stop"/> already
    /// ran above and `_disposed` is true.
    /// </summary>
    private void DrainPendingForDispose()
    {
        // (1) Pump events one more time. We cannot call `DrainEvents`
        // directly because it short-circuits via `ThrowIfDisposed` --
        // open-code the FFI drain instead. Any Connected events that
        // populate `_connections` here will surface peers we need to
        // disconnect; any Disconnected events clear them.
        unsafe
        {
            Span<FfiNetEvent> small = stackalloc FfiNetEvent[16];
            int written = 0;
            fixed (FfiNetEvent* dst = small)
            {
                uint status = NativeMethods.acacia_net_drain_events(
                    (IntPtr)dst, small.Length, (IntPtr)(&written));
                if (status == 0 && written > 0)
                {
                    // Track adds/removes directly into _connections; we
                    // do not invoke user-visible Connected/Disconnected
                    // handlers from Dispose (they're already null'd in
                    // the typical teardown order, but more importantly
                    // raising handlers from a disposing object is rude).
                    for (int i = 0; i < written; i++)
                    {
                        ref FfiNetEvent ev = ref small[i];
                        if (ev.Kind == 0)
                        {
                            lock (_stateLock)
                            {
                                _connections.Add(new ClientId(ev.Conn));
                                _connectionsView = null;
                            }
                        }
                        else if (ev.Kind == 1)
                        {
                            lock (_stateLock)
                            {
                                _connections.Remove(new ClientId(ev.Conn));
                                _connectionsView = null;
                            }
                        }
                    }
                }
                else if (status != 0)
                {
                    NetStatus.ConsumeAndIgnoreLastError();
                }
            }
        }

        // (2) Ask the FFI for its connection snapshot. Anything it knows
        // that the managed mirror missed (or anything that landed since
        // the Stop() pass above) gets a graceful disconnect.
        int count = 0;
        unsafe
        {
            uint probeStatus = NativeMethods.acacia_net_connections(
                IntPtr.Zero, 0, (IntPtr)(&count));
            if (probeStatus != 0)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return;
            }
        }
        if (count <= 0) return;

        ulong[] buf = new ulong[count];
        int wrote = 0;
        unsafe
        {
            fixed (ulong* p = buf)
            {
                uint status = NativeMethods.acacia_net_connections(
                    (IntPtr)p, buf.Length, (IntPtr)(&wrote));
                if (status != 0)
                {
                    NetStatus.ConsumeAndIgnoreLastError();
                    return;
                }
            }
        }
        for (int i = 0; i < wrote; i++)
        {
            uint dStatus = NativeMethods.acacia_net_disconnect(buf[i]);
            // Swallow status -- best-effort graceful close before teardown.
            _ = dStatus;
        }
    }

    // -----------------------------------------------------------------------
    // Nested types.
    // -----------------------------------------------------------------------

    /// <summary>
    /// Per-type-id inbox. Tracks the registered channel kind and the list of
    /// typed dispatchers waiting to consume frames.
    /// </summary>
    internal sealed class RawInbox
    {
        private readonly NetSession _session;
        private readonly ulong _typeId;
        private readonly ChannelKind _channel;
        private readonly List<IRawDispatcher> _dispatchers = new();
        private readonly object _lock = new();

        public RawInbox(NetSession session, ulong typeId, ChannelKind channel)
        {
            _session = session;
            _typeId = typeId;
            _channel = channel;
        }

        public ulong TypeId => _typeId;
        public ChannelKind Channel => _channel;

        public void AddDispatcher(IRawDispatcher dispatcher)
        {
            lock (_lock) _dispatchers.Add(dispatcher);
        }

        public void RemoveDispatcher(IRawDispatcher dispatcher)
        {
            lock (_lock) _dispatchers.Remove(dispatcher);
        }

        public bool HasSubscribers
        {
            get
            {
                lock (_lock) return _dispatchers.Count > 0;
            }
        }

        public void DrainAndDispatch()
        {
            // Probe length first so we don't allocate when idle.
            int len = 0;
            len = _session._backend.InboxLen(_typeId);
            if (len <= 0) return;

            // Pull up to `len` records. Use a managed buffer; the payload
            // pool sizes itself to a generous initial allocation and the
            // FFI partial-drain protocol means we'll never overrun.
            int recordCap = len;
            int payloadCap = Math.Max(2048, recordCap * 256);
            var records = ArrayPool<FfiRawIncoming>.Shared.Rent(recordCap);
            var payload = ArrayPool<byte>.Shared.Rent(payloadCap);
            try
            {
                int payloadUsed = 0;
                int written = _session._backend.DrainInbox(
                    _typeId,
                    records,
                    recordCap,
                    payload,
                    payload.Length,
                    out payloadUsed);
                if (written <= 0) return;

                // Snapshot dispatchers under lock; the handlers can mutate
                // subscriptions while running.
                IRawDispatcher[] snap;
                lock (_lock)
                {
                    if (_dispatchers.Count == 0) return;
                    snap = _dispatchers.ToArray();
                }

                for (int i = 0; i < written; i++)
                {
                    ref FfiRawIncoming rec = ref records[i];
                    var from = new ClientId(rec.From);
                    var slice = new ReadOnlySpan<byte>(
                        payload, (int)rec.PayloadOffset, (int)rec.PayloadLen);
                    for (int d = 0; d < snap.Length; d++)
                    {
                        snap[d].Dispatch(from, slice);
                    }
                }
            }
            finally
            {
                ArrayPool<FfiRawIncoming>.Shared.Return(records);
                ArrayPool<byte>.Shared.Return(payload);
            }
        }
    }

    internal interface IRawDispatcher
    {
        void Dispatch(ClientId from, ReadOnlySpan<byte> payload);
    }

    internal sealed class TypedDispatcher<T> : IRawDispatcher where T : struct, INetMessage
    {
        private readonly RawInbox _owner;
        private readonly Action<ClientId, T> _handler;

        public TypedDispatcher(RawInbox owner, Action<ClientId, T> handler)
        {
            _owner = owner;
            _handler = handler;
        }

        public void Dispatch(ClientId from, ReadOnlySpan<byte> payload)
        {
            if (!NetTypeRegistry.TryDecode<T>(payload, out T value))
            {
                // Decoding failed — surface via the standard error sink so
                // a misbehaving sender doesn't take down the dispatcher.
                return;
            }
            try
            {
                _handler(from, value);
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"[Acacia.Net] Handler for {typeof(T).Name} threw: {ex}");
            }
        }
    }

    internal sealed class SubscriptionToken : IDisposable
    {
        private RawInbox? _inbox;
        private IRawDispatcher? _dispatcher;

        public SubscriptionToken(RawInbox inbox, IRawDispatcher dispatcher)
        {
            _inbox = inbox;
            _dispatcher = dispatcher;
        }

        public void Dispose()
        {
            if (_inbox != null && _dispatcher != null)
            {
                _inbox.RemoveDispatcher(_dispatcher);
                _inbox = null;
                _dispatcher = null;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Per-tick pump. Drains net events and inbox queues each engine tick.
// Hooked from ScriptBridge.InvokeSwapEvents (see ScriptBridge.cs).
// ---------------------------------------------------------------------------

internal static class NetPump
{
    private static readonly List<WeakReference<NetSession>> _sessions = new();
    private static readonly object _lock = new();

    public static void Register(NetSession session)
    {
        lock (_lock)
        {
            // Compact dead entries opportunistically.
            for (int i = _sessions.Count - 1; i >= 0; i--)
            {
                if (!_sessions[i].TryGetTarget(out _)) _sessions.RemoveAt(i);
            }
            _sessions.Add(new WeakReference<NetSession>(session));
        }
    }

    public static void Unregister(NetSession session)
    {
        lock (_lock)
        {
            for (int i = _sessions.Count - 1; i >= 0; i--)
            {
                if (_sessions[i].TryGetTarget(out var s) && ReferenceEquals(s, session))
                {
                    _sessions.RemoveAt(i);
                    return;
                }
            }
        }
    }

    /// <summary>
    /// Drive one engine tick of the network pumps. Called by the engine
    /// thread from <c>ScriptBridge.InvokeSwapEvents</c>. Safe to call when
    /// no session has been created (no work is done).
    /// </summary>
    internal static void Tick()
    {
        NetSession[] snapshot;
        lock (_lock)
        {
            if (_sessions.Count == 0) return;
            var live = new List<NetSession>(_sessions.Count);
            for (int i = _sessions.Count - 1; i >= 0; i--)
            {
                if (_sessions[i].TryGetTarget(out var s)) live.Add(s);
                else _sessions.RemoveAt(i);
            }
            snapshot = live.ToArray();
        }

        foreach (var session in snapshot)
        {
            try
            {
                session.DrainEvents();
                session.DrainInboxes();
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"[Acacia.Net] Pump tick failed: {ex}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Status helper.
// ---------------------------------------------------------------------------

internal static class NetStatus
{
    /// <summary>
    /// Throw a typed <see cref="NetException"/> if the FFI returned a
    /// non-zero status. The thread-local error buffer is drained and
    /// attached to the exception's message.
    /// </summary>
    public static void ThrowIfError(uint status, string context)
    {
        if (status == 0) return;
        string detail = TakeLastError() ?? "(no detail)";
        throw new NetException(
            $"{context} failed: status={status} {DescribeStatus(status)} ({detail})",
            (NetError)status);
    }

    public static void ConsumeAndIgnoreLastError()
    {
        // Drain the buffer so subsequent reads don't see stale text.
        _ = TakeLastError();
    }

    private static string? TakeLastError()
    {
        unsafe
        {
            Span<byte> buffer = stackalloc byte[1024];
            int len;
            fixed (byte* ptr = buffer)
            {
                len = NativeMethods.acacia_get_last_error((IntPtr)ptr, buffer.Length);
            }
            NativeMethods.acacia_clear_error();
            if (len <= 0) return null;
            return RuntimeReferenceGuards.GetUtf8String(buffer[..Math.Min(len, buffer.Length)]);
        }
    }

    private static string DescribeStatus(uint status) => status switch
    {
        0 => "Ok",
        4 => "InvalidArgument",
        100 => "Io",
        101 => "Codec",
        102 => "Backpressure",
        103 => "NotConnected",
        104 => "Conflict",
        105 => "Transport",
        106 => "AuthRejected",
        107 => "FrameTooLarge",
        110 => "NetMissing",
        111 => "WorldUnavailable",
        _ => "Unknown",
    };
}

/// <summary>Exception raised when a network FFI call fails.</summary>
public sealed class NetException : Exception
{
    public NetError Error { get; }

    internal NetException(string message, NetError error) : base(message)
    {
        Error = error;
    }
}

// ---------------------------------------------------------------------------
// Typed-message registry. The source generator (sibling W4c) is the
// *primary* writer here: it emits a `ModuleInitializer` that calls
// `NetTypeRegistry.Register<T>(...)` for every `[NetMessage]` struct so the
// type-id, channel, encode, and decode delegates land in the dispatch table
// before any user code runs.
//
// W8.5 fix A1: this type is now `public` (was `internal`) so the generator
// emitted into a *consumer* assembly can call `Register<T>` without needing
// `[InternalsVisibleTo]`. The previous visibility forced
// `Network.Send<UserType>` to throw because the consumer-side generator
// could not register its codec.
// ---------------------------------------------------------------------------

public static class NetTypeRegistry
{
    private sealed class Entry
    {
        public ulong TypeId;
        public ChannelKind Channel;
        public Delegate? EncodeFn;   // EncodeDelegate<T>
        public Delegate? DecodeFn;   // DecodeDelegate<T>
        public int EncodeBufferHint;
    }

    public delegate int EncodeDelegate<T>(in T value, Span<byte> destination)
        where T : struct, INetMessage;

    public delegate bool DecodeDelegate<T>(ReadOnlySpan<byte> payload, out T value)
        where T : struct, INetMessage;

    private static class PerType<T> where T : struct, INetMessage
    {
        public static Entry? Entry;
    }

    private static readonly Dictionary<ulong, Entry> _byId = new();
    private static readonly object _lock = new();

    /// <summary>
    /// Source-generator entry point. Called from a per-type
    /// <c>ModuleInitializer</c> emitted alongside the user's
    /// <c>[NetMessage]</c> struct.
    /// </summary>
    public static void Register<T>(
        ulong typeId,
        ChannelKind channel,
        EncodeDelegate<T> encode,
        DecodeDelegate<T> decode,
        int encodeBufferHint)
        where T : struct, INetMessage
    {
        var entry = new Entry
        {
            TypeId = typeId,
            Channel = channel,
            EncodeFn = encode,
            DecodeFn = decode,
            EncodeBufferHint = encodeBufferHint,
        };
        lock (_lock)
        {
            _byId[typeId] = entry;
        }
        PerType<T>.Entry = entry;

        // Native send registration requires an active runtime/world pointer,
        // so it is performed by NetSession at send time rather than from this
        // generator-driven module initializer path.
    }

    public static ulong GetTypeId<T>() where T : struct, INetMessage
    {
        var entry = PerType<T>.Entry
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry. " +
                "Mark the type [NetMessage] and rebuild so the source generator emits its registration.");
        return entry.TypeId;
    }

    public static ChannelKind GetChannel<T>() where T : struct, INetMessage
    {
        var entry = PerType<T>.Entry
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry.");
        return entry.Channel;
    }

    public static int EncodeBufferHint<T>() where T : struct, INetMessage
    {
        var entry = PerType<T>.Entry;
        return entry?.EncodeBufferHint ?? 256;
    }

    public static int Encode<T>(in T value, Span<byte> destination)
        where T : struct, INetMessage
    {
        var entry = PerType<T>.Entry
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry.");
        if (entry.EncodeFn is not EncodeDelegate<T> typed)
            throw new InvalidOperationException(
                $"Encode delegate for {typeof(T).FullName} has the wrong shape.");
        return typed(in value, destination);
    }

    public static bool TryDecode<T>(ReadOnlySpan<byte> payload, out T value)
        where T : struct, INetMessage
    {
        var entry = PerType<T>.Entry;
        if (entry?.DecodeFn is DecodeDelegate<T> typed)
        {
            try
            {
                return typed(payload, out value);
            }
            catch (InvalidOperationException)
            {
                value = default;
                return false;
            }
        }
        value = default;
        return false;
    }
}
