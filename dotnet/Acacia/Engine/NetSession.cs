// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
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
using System.Text;
using System.Threading;

namespace Acacia.Engine;

internal enum EcsIrBridgeRole : byte
{
    Offline = 0,
    Client = 1,
    Server = 2,
    Host = 3,
}

internal interface IEcsIrBridge
{
    bool IsWorldAvailable { get; }
    ulong MessageTypeId { get; }
    uint SetSession(EcsIrBridgeRole role, ulong generation);
    uint PeerConnected(ulong peer);
    uint PeerDisconnected(ulong peer);
    uint LeaseDisconnect(out FfiReplicationBridgeDisconnectLease lease);
    uint CompleteDisconnect(ulong requestId, bool accepted);
    uint PushInbound(ulong peer, ReadOnlySpan<byte> payload);
    uint OutboundNextLength(out int length);
    uint LeaseOutbound(byte[] payload, int capacity, out FfiReplicationBridgeLease lease);
    uint CompleteOutbound(ulong leaseId, bool accepted);
}

internal sealed class NativeEcsIrBridge : IEcsIrBridge
{
    internal static readonly NativeEcsIrBridge Instance = new();

    private NativeEcsIrBridge()
    {
    }

    public unsafe bool IsWorldAvailable
    {
        get
        {
            FfiSessionStatus status = default;
            uint result = NativeMethods.acacia_net_session_status((IntPtr)(&status));
            if (result == (uint)NetError.WorldUnavailable)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return false;
            }
            NetStatus.ThrowIfError(result, "acacia_net_session_status");
            return true;
        }
    }

    public ulong MessageTypeId => NativeMethods.acacia_net_ecs_ir_message_type_id();

    public uint SetSession(EcsIrBridgeRole role, ulong generation) =>
        NativeMethods.acacia_net_ecs_ir_set_session((byte)role, generation);

    public uint PeerConnected(ulong peer) =>
        NativeMethods.acacia_net_ecs_ir_peer_connected(peer);

    public uint PeerDisconnected(ulong peer) =>
        NativeMethods.acacia_net_ecs_ir_peer_disconnected(peer);

    public unsafe uint LeaseDisconnect(out FfiReplicationBridgeDisconnectLease lease)
    {
        FfiReplicationBridgeDisconnectLease value = default;
        uint status = NativeMethods.acacia_net_ecs_ir_disconnect_lease((IntPtr)(&value));
        lease = value;
        return status;
    }

    public uint CompleteDisconnect(ulong requestId, bool accepted) =>
        NativeMethods.acacia_net_ecs_ir_disconnect_complete(
            requestId,
            accepted ? (byte)1 : (byte)0);

    public unsafe uint PushInbound(ulong peer, ReadOnlySpan<byte> payload)
    {
        fixed (byte* ptr = payload)
        {
            return NativeMethods.acacia_net_ecs_ir_push_inbound(
                peer,
                (IntPtr)ptr,
                payload.Length);
        }
    }

    public unsafe uint OutboundNextLength(out int length)
    {
        int value = -1;
        uint status = NativeMethods.acacia_net_ecs_ir_outbound_next_len((IntPtr)(&value));
        length = value;
        return status;
    }

    public unsafe uint LeaseOutbound(
        byte[] payload,
        int capacity,
        out FfiReplicationBridgeLease lease)
    {
        FfiReplicationBridgeLease value = default;
        fixed (byte* ptr = payload)
        {
            uint status = NativeMethods.acacia_net_ecs_ir_outbound_lease(
                (IntPtr)(&value),
                (IntPtr)ptr,
                capacity);
            lease = value;
            return status;
        }
    }

    public uint CompleteOutbound(ulong leaseId, bool accepted) =>
        NativeMethods.acacia_net_ecs_ir_outbound_complete(
            leaseId,
            accepted ? (byte)1 : (byte)0);
}

/// <summary>
/// A managed networking session. Most games use the world-owned default view
/// through <see cref="Network"/>. Sessions from <see cref="Create"/> own
/// independent managed transports and reject native QUIC; use
/// <see cref="CreateStandalone()"/> for an isolated native harness world.
/// </summary>
public sealed class NetSession : IDisposable
{
    private static long _ecsIrGenerationCounter;

    // -----------------------------------------------------------------------
    // State (per session). All FFI calls today share the singleton `Net`
    // resource installed by `NetPlugin::build`. The session abstraction
    // matters for the *managed* surface: subscriptions, event subscribers,
    // and pumps are partitioned by `NetSession` instance even though the
    // wire is shared until the engine grows multi-resource support.
    // -----------------------------------------------------------------------

    private readonly bool _allowsNativeQuic;
    private readonly IEcsIrBridge? _ecsIrBridge;
    private bool _disposed;

    private bool _isServer;
    private bool _isClient;
    private bool _isHost;
    private INetBackend _backend;
    private bool _backendActive;
    private bool _stopping;
    private bool _managedPlayClosing;
    private int _activeNetworkOperations;
    private ClientId _serverConnection = ClientId.None;
    private ClientId _pendingServerConnection = ClientId.None;
    private string _lastErrorDetail = "";
    private bool _lastErrorDetailTruncated;
    private ulong _nativeGeneration;
    private ulong _engineEventsDropped;
    private ulong _managedEventsDropped;

    // W8.5 fix A2: when non-zero, this is the handle returned by
    // `acacia_net_standalone_create`; Dispose calls
    // `acacia_net_standalone_destroy` on it.
    private ulong _standaloneHandle;
    private int _standaloneOwnerThreadId;

    private readonly HashSet<ClientId> _connections = new();
    private IReadOnlyCollection<ClientId>? _connectionsView;

    private readonly object _stateLock = new();
    private readonly object _eventLock = new();

    // W10 fix #10: cache the pump-published local client id. -1 means the
    // authority handshake has not been published yet. We use a signed
    // backing store so this remains distinct from
    // `ClientId.None == 0` on servers and hosts.
    private long _cachedLocalClientId = -1;

    // Typed-message dispatch table. The source generator emits per-type
    // entries via `OnMessage<T>` at startup; subscribers fire in registration
    // order each tick.
    private readonly Dictionary<ulong, RawInbox> _inboxes = new();
    private readonly Dictionary<ulong, ChannelKind> _registeredSendTypes = new();
    private EcsIrBridgeRole _ecsIrRole;
    private EcsIrBridgeRole? _pendingEcsIrRole;
    private bool _ecsIrDeactivationPending;
    private ulong _ecsIrMessageTypeId;
    private RawInbox? _ecsIrInbox;
    private PendingEcsIrInbound? _pendingEcsIrInbound;

    internal const int MaxEcsIrOutboundBatchesPerPump = 1024;

    internal const int MaxLocalDeliveryCount = 1024;
    internal const int MaxLocalDeliveryBytes = NetworkPayloadLimits.MaxApplicationPayloadBytes;
    private readonly object _localDeliveryLock = new();
    private readonly Queue<LocalIncoming> _localDeliveries = new();
    private int _localDeliveryBytes;

    /// <summary>Raised once per accepted remote peer.</summary>
    private Action<ClientId>? _clientConnected;
    public event Action<ClientId> ClientConnected
    {
        add
        {
            using IDisposable admission = ManagedServiceStartGate.Enter();
            lock (_eventLock)
                _clientConnected += value;
        }
        remove
        {
            lock (_eventLock)
                _clientConnected -= value;
        }
    }

    /// <summary>Raised once per peer-loss (graceful or otherwise).</summary>
    private Action<ClientId, DisconnectReason>? _clientDisconnected;
    public event Action<ClientId, DisconnectReason> ClientDisconnected
    {
        add
        {
            using IDisposable admission = ManagedServiceStartGate.Enter();
            lock (_eventLock)
                _clientDisconnected += value;
        }
        remove
        {
            lock (_eventLock)
                _clientDisconnected -= value;
        }
    }

    /// <summary>Raised whenever the transport surface reports an error.</summary>
    private Action<ClientId, NetError>? _connectionError;
    public event Action<ClientId, NetError> ConnectionError
    {
        add
        {
            using IDisposable admission = ManagedServiceStartGate.Enter();
            lock (_eventLock)
                _connectionError += value;
        }
        remove
        {
            lock (_eventLock)
                _connectionError -= value;
        }
    }

    private void RaiseClientConnected(ClientId client)
    {
        Action<ClientId>? callback;
        lock (_eventLock)
            callback = _clientConnected;
        callback?.Invoke(client);
    }

    private void RaiseClientDisconnected(ClientId client, DisconnectReason reason)
    {
        Action<ClientId, DisconnectReason>? callback;
        lock (_eventLock)
            callback = _clientDisconnected;
        callback?.Invoke(client, reason);
    }

    private void RaiseConnectionError(ClientId client, NetError error)
    {
        Action<ClientId, NetError>? callback;
        lock (_eventLock)
            callback = _connectionError;
        callback?.Invoke(client, error);
    }

    private void ClearEventHandlers()
    {
        lock (_eventLock)
        {
            _clientConnected = null;
            _clientDisconnected = null;
            _connectionError = null;
        }
    }

    private NetSession(bool allowsNativeQuic)
        : this(
            CreateInitialBackend(allowsNativeQuic),
            allowsNativeQuic,
            allowsNativeQuic ? NativeEcsIrBridge.Instance : null)
    {
    }

    private static INetBackend CreateInitialBackend(bool allowsNativeQuic)
    {
#if ACACIA_BROWSER
        return new ManagedWebSocketNetBackend();
#else
        return allowsNativeQuic ? new NativeNetBackend() : new ManagedWebSocketNetBackend();
#endif
    }

    internal NetSession(
        INetBackend backend,
        bool allowsNativeQuic = false,
        IEcsIrBridge? ecsIrBridge = null)
    {
        ArgumentNullException.ThrowIfNull(backend);
        _allowsNativeQuic = allowsNativeQuic;
        _backend = backend;
        _ecsIrBridge = ecsIrBridge;
    }

    /// <summary>
    /// Construct an independent managed-transport session. Native QUIC is not
    /// available from this factory because it belongs to an engine world.
    /// </summary>
    /// <remarks>
    /// For isolated native QUIC peers in a harness, use
    /// <see cref="CreateStandalone()"/> and drive each standalone world
    /// on its owning engine thread.
    /// </remarks>
    public static NetSession Create()
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();
        var session = new NetSession(allowsNativeQuic: false);
        NetPump.Register(session);
        return session;
    }

    /// <summary>Constructs the implicit "default" session used by <see cref="Network"/>.</summary>
    internal static NetSession CreateDefault()
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();
        var session = new NetSession(allowsNativeQuic: true);
        NetPump.Register(session);
        return session;
    }

    /// <summary>
    /// Bootstrap a self-contained session backed by a minimal
    /// in-proc <c>App + World</c> and <c>NetPlugin</c>. Intended for samples,
    /// harnesses, and integration tests that want to exercise the network
    /// surface *without* the full engine runtime hosting the world pointer.
    /// This is the explicit native multi-peer harness path.
    /// </summary>
    /// <remarks>
    /// <para>Production games continue to drive the engine runtime; the runtime
    /// installs the world pointer through its existing path. A
    /// <see cref="NetSession"/> built here is the *only* world-installer on
    /// this thread for its lifetime.</para>
    /// <para>The returned session must be driven with <see cref="Tick"/> each
    /// frame (the FFI is single-threaded same-thread). <see cref="Dispose"/>
    /// tears down the standalone App and clears the world pointer.</para>
    /// <para>Call <see cref="StartClient(NetworkClientOptions)"/> after construction
    /// to dial an authenticated server. Use <see cref="CreateStandalone(NetworkServerOptions)"/>
    /// to create an authenticated standalone server.</para>
    /// </remarks>
    public static NetSession CreateStandalone()
    {
#if ACACIA_BROWSER
        throw new PlatformNotSupportedException(
            "Browser builds do not support standalone native network sessions.");
#else
        using IDisposable admission = ManagedServiceStartGate.Enter();
        var session = new NetSession(allowsNativeQuic: true);
        ulong handle = 0;
        unsafe
        {
            uint status;
            status = NativeMethods.acacia_net_standalone_create((IntPtr)(&handle));
            NetStatus.ThrowIfError(status, "acacia_net_standalone_create");
        }
        session._standaloneHandle = handle;
        session._standaloneOwnerThreadId = Environment.CurrentManagedThreadId;
        NetPump.Register(session);
        return session;
#endif
    }

    public static NetSession CreateStandalone(NetworkServerOptions options)
    {
#if ACACIA_BROWSER
        throw new PlatformNotSupportedException(
            "Browser builds do not support standalone native network sessions.");
#else
        ArgumentNullException.ThrowIfNull(options);
        NetSession session = CreateStandalone();
        try
        {
            session.StartServer(options);
            return session;
        }
        catch
        {
            session.Dispose();
            throw;
        }
#endif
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
        if (!TryEnterNetworkOperation(out NetworkOperationAdmission admission))
            return;
        using (admission)
        {
        if (_standaloneHandle != 0)
        {
            uint status = NativeMethods.acacia_net_standalone_tick(_standaloneHandle);
            NetStatus.ThrowIfError(status, "acacia_net_standalone_tick");
        }
        _backend.Tick();
        // After the App update, drain the C# managed pumps (events + inboxes).
        DrainEvents();
        DrainInboxes();
        }
    }

    // -----------------------------------------------------------------------
    // Lifecycle.
    // -----------------------------------------------------------------------

    /// <summary>Start a listening server using an explicit transport.</summary>
    public void StartServer(NetworkServerOptions options)
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(options);
#if ACACIA_BROWSER
        throw new PlatformNotSupportedException("Browser builds cannot start a network server.");
#else
        EnsureInactiveForStart();
        try
        {
            UseBackend(options.Transport);
            PrepareEcsIrTransport();
            RebindBackendRegistrations();
            _backend.Listen(options);
            lock (_stateLock)
            {
                _backendActive = true;
                _isServer = true;
            }
            ActivateEcsIrBridge(EcsIrBridgeRole.Server);
            SetCachedLocalClientId(0);
        }
        catch
        {
            ResetAfterStartFailure();
            throw;
        }
#endif
    }

    /// <summary>Connect to a server using an explicit transport endpoint.</summary>
    public void StartClient(NetworkClientOptions options)
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(options);
        EnsureInactiveForStart();
        try
        {
            UseBackend(options.Endpoint.Transport);
            PrepareEcsIrTransport();
            RebindBackendRegistrations();
            SetCachedLocalClientId(-1);
            ClientId upstream = _backend.Connect(options);
            lock (_stateLock)
            {
                _backendActive = true;
                _pendingServerConnection = upstream;
                _serverConnection = ClientId.None;
                _isClient = true;
            }
            ActivateEcsIrBridge(EcsIrBridgeRole.Client);
        }
        catch
        {
            ResetAfterStartFailure();
            throw;
        }
    }

    /// <summary>Start as host using an explicit server transport.</summary>
    public void StartHost(NetworkServerOptions options)
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(options);
#if ACACIA_BROWSER
        throw new PlatformNotSupportedException("Browser builds cannot start a network host.");
#else
        EnsureInactiveForStart();
        try
        {
            UseBackend(options.Transport);
            PrepareEcsIrTransport();
            RebindBackendRegistrations();
            if (options.Transport == NetworkTransportKind.Quic)
            {
                if (_backend is not NativeNetBackend nativeBackend)
                    throw new InvalidOperationException("Native QUIC backend is unavailable.");
                nativeBackend.Host(options);
            }
            else if (options.Transport == NetworkTransportKind.WebSocket)
            {
                // A host owns the server role locally. Dialing its public
                // listener creates a fake peer and makes local delivery depend
                // on a socket handshake, so managed WebSocket hosts listen only.
                _backend.Listen(options);
            }
            else
            {
                throw new NotSupportedException($"Network transport {options.Transport} does not support host mode.");
            }
            lock (_stateLock)
            {
                _backendActive = true;
                _isServer = true;
                _isClient = true;
                _isHost = true;
                _serverConnection = ClientId.None;
                _pendingServerConnection = ClientId.None;
            }
            ActivateEcsIrBridge(EcsIrBridgeRole.Host);
            SetCachedLocalClientId(0);
        }
        catch
        {
            ResetAfterStartFailure();
            throw;
        }
#endif
    }

    /// <summary>Stop the session, dropping every connection.</summary>
    public void Stop()
    {
        if (!TryEnterNetworkOperation(out NetworkOperationAdmission admission))
            return;
        using (admission)
            StopCore();
    }

    private void StopCore()
    {
        ThrowIfDisposed();
        ClientId[] toClose;
        bool retryEcsIrDeactivation;
        lock (_stateLock)
        {
            retryEcsIrDeactivation = _ecsIrDeactivationPending
                && !_backendActive
                && !_isServer
                && !_isClient
                && _connections.Count == 0
                && !_stopping;
            if (retryEcsIrDeactivation)
            {
                toClose = Array.Empty<ClientId>();
            }
            else
            {
                if (!_backendActive
                    && !_isServer
                    && !_isClient
                    && _connections.Count == 0
                    && !_stopping
                    && !_ecsIrDeactivationPending)
                {
                    return;
                }
                _stopping = true;
                toClose = new ClientId[_connections.Count];
                _connections.CopyTo(toClose);
            }
        }
        if (retryEcsIrDeactivation)
        {
            DeactivateEcsIrBridge();
            ClearLocalDeliveries();
            SetCachedLocalClientId(-1);
            return;
        }
        foreach (var c in toClose)
        {
            try
            {
                _backend.Disconnect(c);
            }
            catch (NetException exception) when (exception.Error == NetError.NotConnected)
            {
                // A previous Stop attempt may have closed the transport peer
                // before bridge notification or backend shutdown failed.
            }
            NotifyEcsIrPeerDisconnected(c);
        }
        _backend.Stop();
        lock (_stateLock)
        {
            SetCachedLocalClientId(-1);
            _connections.Clear();
            _connectionsView = null;
            _serverConnection = ClientId.None;
            _pendingServerConnection = ClientId.None;
            _backendActive = false;
            _isServer = false;
            _isClient = false;
            _isHost = false;
            _stopping = false;
        }
        DeactivateEcsIrBridge();
        ClearLocalDeliveries();
    }

    private void EnsureInactiveForStart()
    {
        lock (_stateLock)
        {
            if (_backendActive
                || _stopping
                || _ecsIrDeactivationPending
                || _isServer
                || _isClient
                || _connections.Count != 0)
                throw new InvalidOperationException("Network session is already active. Stop it before starting another role.");
        }
    }

    private void ResetAfterStartFailure()
    {
        bool stopped = true;
        try
        {
            _backend.Stop();
        }
        catch
        {
            // The start call already owns the actionable exception. Cleanup is
            // best-effort because the unchanged FFI has no rollback primitive.
            stopped = false;
        }
        lock (_stateLock)
        {
            SetCachedLocalClientId(-1);
            _connections.Clear();
            _connectionsView = null;
            _serverConnection = ClientId.None;
            _pendingServerConnection = ClientId.None;
            _backendActive = !stopped;
            _stopping = !stopped;
            _isServer = false;
            _isClient = false;
            _isHost = false;
        }
        ClearLocalDeliveries();
        ClearPendingEcsIrInbound();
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

    public bool IsStopping
    {
        get
        {
            lock (_stateLock) return _stopping || _ecsIrDeactivationPending;
        }
    }

    /// <summary>Detail carried by the most recently observed transport error.</summary>
    public string LastErrorDetail
    {
        get
        {
            lock (_stateLock) return _lastErrorDetail;
        }
    }

    /// <summary>Whether <see cref="LastErrorDetail"/> was truncated by the native ABI.</summary>
    public bool LastErrorDetailTruncated
    {
        get
        {
            lock (_stateLock) return _lastErrorDetailTruncated;
        }
    }

    /// <summary>Lifecycle events dropped from the engine-facing bounded queue.</summary>
    public ulong EngineEventsDropped
    {
        get
        {
            lock (_stateLock) return _engineEventsDropped;
        }
    }

    /// <summary>Lifecycle events dropped from the managed-facing bounded queue.</summary>
    public ulong ManagedEventsDropped
    {
        get
        {
            lock (_stateLock) return _managedEventsDropped;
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

    /// <summary>
    /// Retrieves the validated join-ticket principal bound to an accepted
    /// client connection. The identity is available before
    /// <see cref="ClientConnected"/> runs and disappears on disconnect.
    /// </summary>
    public bool TryGetAuthenticatedIdentity(
        ClientId client,
        out JoinTicketIdentity? identity)
    {
        ThrowIfDisposed();
        if (!TryEnterNetworkOperation(out NetworkOperationAdmission admission))
        {
            identity = null;
            return false;
        }
        using (admission)
        {
            if (!client.IsValid)
            {
                identity = null;
                return false;
            }
            return _backend.TryGetAuthenticatedIdentity(client, out identity);
        }
    }

    // -----------------------------------------------------------------------
    // W10 fix #10: cached local-client-id reader.
    //
    // Pre-W10 every `Network.LocalClientId` read crossed the managed/native
    // boundary, and `NetworkIdentity.IsOwner` issued the read twice (once
    // for the IsValid guard, once for the comparison). On a hot replication
    // tick the FFI cost dominated. The pump now publishes the value and
    // invalidates it from a small set of lifecycle hooks:
    //   * `StartServer` succeeds  -> set to ClientId.None (servers have no peer link to themselves)
    //   * `StartClient` is called -> unpublish until the handshake completes
    //   * Connected event         -> publish after the upstream link is visible
    //   * Disconnected event      -> unpublish before removing the upstream link
    //   * Stop / Dispose          -> unpublish before clearing connection state
    // -----------------------------------------------------------------------

    /// <summary>
    /// The cached local client id for this session. See
    /// <see cref="Network.LocalClientId"/> for semantics.
    /// </summary>
    public ClientId LocalClientId
    {
        get
        {
            if (!TryEnterNetworkOperation(out NetworkOperationAdmission admission))
                return ClientId.None;
            using (admission)
            {
                long snapshot = Interlocked.Read(ref _cachedLocalClientId);
                return snapshot >= 0
                    ? new ClientId((ulong)snapshot)
                    : ClientId.None;
            }
        }
    }

    /// <summary>
    /// Force the cached local client id to a specific value. Set to
    /// <c>-1</c> to mark it unpublished.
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
        using NetworkOperationAdmission admission = EnterNetworkOperation();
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
        using NetworkOperationAdmission admission = EnterNetworkOperation();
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
        using NetworkOperationAdmission admission = EnterNetworkOperation();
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
        using IDisposable admission = ManagedServiceStartGate.Enter();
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
        TryActivatePendingEcsIrBridge();
        Span<FfiNetEvent> small = stackalloc FfiNetEvent[16];
        int total = 0;
        int written;
        do
        {
            written = _backend.DrainEvents(small);
            DispatchEvents(small[..written]);
            total += written;
        }
        while (written == small.Length && total < 4096);
        ObserveSessionStatus();
    }

    internal void DrainInboxes()
    {
        if (!_backendActive && _standaloneHandle == 0)
            return;
        DrainEcsIrInbound();
        // The inbox dispatch list can change while we iterate (e.g. a
        // handler subscribing another type), so snapshot first.
        RawInbox[] snapshot;
        lock (_inboxes)
        {
            if (_inboxes.Count == 0)
            {
                snapshot = Array.Empty<RawInbox>();
            }
            else
            {
                snapshot = new RawInbox[_inboxes.Count];
                _inboxes.Values.CopyTo(snapshot, 0);
            }
        }

        foreach (var inbox in snapshot)
        {
            inbox.DrainAndDispatch();
        }
        DrainLocalDeliveries();
        PumpEcsIrOutbound();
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
                            if (isClientRole)
                            {
                                if (!_pendingServerConnection.IsValid
                                    || _pendingServerConnection != client)
                                {
                                    throw new InvalidOperationException(
                                        "Authenticated server connection did not match the pending dial.");
                                }
                                _pendingServerConnection = ClientId.None;
                                _serverConnection = client;
                            }
                        }
                        if (isClientRole && !TryPublishLocalClientId())
                        {
                            FailClientIdentityPublication(client);
                            return;
                        }
                        NotifyEcsIrPeerConnected(client);
                        RaiseClientConnected(client);
                        break;
                    }
                case 1: // Disconnected
                    {
                        var client = new ClientId(ev.Conn);
                        bool clearLocal;
                        bool upstreamDisconnected;
                        lock (_stateLock)
                        {
                            clearLocal = _isClient && !_isServer;
                            upstreamDisconnected = clearLocal && _serverConnection == client;
                            if (clearLocal && _pendingServerConnection == client)
                            {
                                _pendingServerConnection = ClientId.None;
                                upstreamDisconnected = true;
                            }
                            if (upstreamDisconnected)
                                SetCachedLocalClientId(-1);
                            _connections.Remove(client);
                            _connectionsView = null;
                            if (_serverConnection == client)
                                _serverConnection = ClientId.None;
                            if (upstreamDisconnected)
                            {
                                _isClient = false;
                                _isHost = false;
                            }
                        }
                        NotifyEcsIrPeerDisconnected(client);
                        if (upstreamDisconnected)
                            StopBackendAfterClientTerminalEvent();
                        RaiseClientDisconnected(client, DecodeDisconnect(ev.DisconnectReason));
                        break;
                    }
                case 2: // Error
                    {
                        var client = ev.HasConn != 0 ? new ClientId(ev.Conn) : ClientId.None;
                        SetLastErrorDetail(DecodeEventDetail(ev), ev.DetailTruncated != 0);
                        ResetClientRoleAfterError(client);
                        RaiseConnectionError(client, NetError.Transport);
                        break;
                    }
            }
        }
    }

    private void ObserveSessionStatus()
    {
        if (_backend.Kind != NetworkTransportKind.Quic)
        {
            ObserveManagedBackendStatus();
            return;
        }

        FfiSessionStatus status = default;
        unsafe
        {
            uint result = NativeMethods.acacia_net_session_status((IntPtr)(&status));
            if (result != 0)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return;
            }
        }

        ulong newlyDropped;
        bool refreshConnections;
        bool stopped;
        lock (_stateLock)
        {
            bool generationChanged = status.Generation != _nativeGeneration;
            newlyDropped = generationChanged || status.FfiEventsDropped < _managedEventsDropped
                ? status.FfiEventsDropped
                : status.FfiEventsDropped - _managedEventsDropped;
            refreshConnections = newlyDropped != 0;
            _nativeGeneration = status.Generation;
            _engineEventsDropped = status.EngineEventsDropped;
            _managedEventsDropped = status.FfiEventsDropped;
            stopped = status.State == 0;

            if (stopped)
            {
                SetCachedLocalClientId(-1);
                _backendActive = false;
                _isServer = false;
                _isClient = false;
                _isHost = false;
                _serverConnection = ClientId.None;
                _pendingServerConnection = ClientId.None;
                refreshConnections = _connections.Count != 0;
            }
        }

        if (refreshConnections)
            ReconcileConnections(_backend.ConnectionsSnapshot());
        if (stopped)
            DeactivateEcsIrBridge();
        if (newlyDropped == 0)
            return;

        string detail = $"Managed network event polling dropped {newlyDropped} oldest lifecycle event(s).";
        SetLastErrorDetail(detail, truncated: false);
        RaiseConnectionError(ClientId.None, NetError.Backpressure);
    }

    private void ObserveManagedBackendStatus()
    {
        ulong dropped = _backend.DroppedEventCount;
        ulong newlyDropped;
        lock (_stateLock)
        {
            newlyDropped = dropped < _managedEventsDropped
                ? dropped
                : dropped - _managedEventsDropped;
            _managedEventsDropped = dropped;
            _engineEventsDropped = 0;
        }
        if (newlyDropped == 0)
            return;

        ReconcileConnections(_backend.ConnectionsSnapshot());
        string detail = $"Managed WebSocket event queue dropped {newlyDropped} newest lifecycle event(s); connection state was reconciled.";
        SetLastErrorDetail(detail, truncated: false);
        RaiseConnectionError(ClientId.None, NetError.Backpressure);
    }

    private void ReconcileConnections(IReadOnlyCollection<ClientId> connections)
    {
        ClientId[] removed;
        ClientId[] added;
        bool publishLocalClientId = false;
        bool stopClientBackend = false;
        ClientId publishedServerConnection = ClientId.None;
        lock (_stateLock)
        {
            var next = new HashSet<ClientId>(connections);
            removed = _connections.Where(connection => !next.Contains(connection)).ToArray();
            added = next.Where(connection => !_connections.Contains(connection)).ToArray();

            if (_isClient && !_isServer)
            {
                ClientId upstream = _serverConnection.IsValid
                    ? _serverConnection
                    : _pendingServerConnection;
                if (!upstream.IsValid)
                {
                    if (next.Count != 0)
                    {
                        throw new InvalidOperationException(
                            "Authenticated server connection has no pending dial.");
                    }
                }
                else if (next.Contains(upstream))
                {
                    if (!_serverConnection.IsValid)
                    {
                        _pendingServerConnection = ClientId.None;
                        _serverConnection = upstream;
                        publishLocalClientId = true;
                        publishedServerConnection = upstream;
                    }
                }
                else if (next.Count != 0)
                {
                    throw new InvalidOperationException(
                        "Authenticated server connection did not match the pending dial.");
                }
                else
                {
                    SetCachedLocalClientId(-1);
                    _serverConnection = ClientId.None;
                    _pendingServerConnection = ClientId.None;
                    _isClient = false;
                    _isHost = false;
                    stopClientBackend = true;
                }
            }

            _connections.Clear();
            foreach (ClientId connection in next)
                _connections.Add(connection);
            _connectionsView = null;
        }
        if (publishLocalClientId && !TryPublishLocalClientId())
        {
            FailClientIdentityPublication(publishedServerConnection);
            return;
        }
        foreach (ClientId connection in removed)
            NotifyEcsIrPeerDisconnected(connection);
        foreach (ClientId connection in added)
            NotifyEcsIrPeerConnected(connection);
        if (stopClientBackend)
            StopBackendAfterClientTerminalEvent();
    }

    private bool TryPublishLocalClientId()
    {
        ClientId local = _backend.LocalClientId;
        if (!local.IsValid)
            return false;
        SetCachedLocalClientId((long)local.Raw);
        return true;
    }

    private void FailClientIdentityPublication(ClientId client)
    {
        SetLastErrorDetail(
            "Authenticated client connection lost its authoritative identity before publication.",
            truncated: false);
        ResetClientRoleAfterError(client);
        RaiseConnectionError(client, NetError.Transport);
    }

    private void SetLastErrorDetail(string detail, bool truncated)
    {
        lock (_stateLock)
        {
            _lastErrorDetail = detail;
            _lastErrorDetailTruncated = truncated;
        }
    }

    private static unsafe string DecodeEventDetail(FfiNetEvent ev)
    {
        int length = Math.Min(ev.DetailLen, (ushort)240);
        if (length == 0)
            return "";
        byte* detail = ev.Detail;
        return Encoding.UTF8.GetString(detail, length);
    }

    private void ResetClientRoleAfterError(ClientId client)
    {
        bool resetLocalId = false;
        lock (_stateLock)
        {
            if (!_isClient
                || (_serverConnection != client && _pendingServerConnection != client))
                return;
            resetLocalId = !_isServer;
            if (resetLocalId)
                SetCachedLocalClientId(-1);
            _connections.Remove(client);
            _connectionsView = null;
            _serverConnection = ClientId.None;
            _pendingServerConnection = ClientId.None;
            _isClient = false;
            _isHost = false;
        }
        if (resetLocalId)
        {
            NotifyEcsIrPeerDisconnected(client);
            StopBackendAfterClientTerminalEvent();
        }
    }

    private void StopBackendAfterClientTerminalEvent()
    {
        lock (_stateLock)
            _stopping = true;
        try
        {
            _backend.Stop();
        }
        catch
        {
            // Keep the backend visible and stopping so the public Stop method
            // can retry cleanup without obscuring the terminal event.
            return;
        }
        lock (_stateLock)
        {
            _backendActive = false;
            _stopping = false;
        }
        DeactivateEcsIrBridge();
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
                $"Network.Send(SendTarget.Server) failed: no active server connection.");
        }
        SendBytesUnit(target, typeId, channel, payload, len);
    }

    private void SendBytesUnit(ClientId target, ulong typeId, ChannelKind channel, byte[] payload, int len)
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
            throw new NetException("Local network payload exceeds the application payload limit.", NetError.FrameTooLarge);

        byte[] owned = payload.ToArray();
        lock (_localDeliveryLock)
        {
            if (_localDeliveries.Count >= MaxLocalDeliveryCount
                || owned.Length > MaxLocalDeliveryBytes - _localDeliveryBytes)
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
        if (transport == NetworkTransportKind.Quic && !_allowsNativeQuic)
        {
            throw new InvalidOperationException(
                "Native QUIC belongs to the engine world's default session. Use Network.* in a game or NetSession.CreateStandalone() in an isolated harness.");
        }
#if ACACIA_BROWSER
        if (transport == NetworkTransportKind.Quic)
            throw new PlatformNotSupportedException($"Browser builds do not support {transport} networking.");
#endif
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

        if (_ecsIrMessageTypeId != 0)
            _backend.RegisterRecv(_ecsIrMessageTypeId, ChannelKind.ReliableOrdered);
    }

    private bool DrivesEcsIrBridge =>
        _ecsIrBridge is not null
        && IsRuntimeWorldBridgeOwner(_allowsNativeQuic, _standaloneHandle);

    internal static bool IsRuntimeWorldBridgeOwner(
        bool allowsNativeQuic,
        ulong standaloneHandle) =>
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
        if (!DrivesEcsIrBridge
            || !_pendingEcsIrRole.HasValue
            || !_ecsIrBridge!.IsWorldAvailable)
        {
            return;
        }

        BindEcsIrTransport();
        ulong generation = NextEcsIrGeneration();
        EcsIrBridgeRole role = _pendingEcsIrRole.Value;
        uint status = _ecsIrBridge.SetSession(role, generation);
        NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_set_session");
        _ecsIrRole = role;
        _ecsIrDeactivationPending = false;
        _pendingEcsIrRole = null;

        ClientId[] established;
        lock (_stateLock)
        {
            established = new ClientId[_connections.Count];
            _connections.CopyTo(established);
        }
        foreach (ClientId peer in established)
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
        ulong generation = NextEcsIrGeneration();
        uint status = _ecsIrBridge!.SetSession(EcsIrBridgeRole.Offline, generation);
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

    private static ulong NextEcsIrGeneration()
    {
        long generation = Interlocked.Increment(ref _ecsIrGenerationCounter);
        if (generation <= 0)
        {
            throw new InvalidOperationException(
                "The ECS IR replication generation counter is exhausted.");
        }
        return (ulong)generation;
    }

    private void BindEcsIrTransport()
    {
        if (_ecsIrMessageTypeId == 0)
        {
            _ecsIrMessageTypeId = _ecsIrBridge!.MessageTypeId;
            if (_ecsIrMessageTypeId == 0)
            {
                throw new BadImageFormatException(
                    "The ECS IR replication message type id must be non-zero.");
            }
            _ecsIrInbox = new RawInbox(
                this,
                _ecsIrMessageTypeId,
                ChannelKind.ReliableOrdered);
        }

        EnsureSendRegistered(_ecsIrMessageTypeId, ChannelKind.ReliableOrdered);
        _backend.RegisterRecv(_ecsIrMessageTypeId, ChannelKind.ReliableOrdered);
    }

    private void NotifyEcsIrPeerConnected(ClientId peer)
    {
        if (!DrivesEcsIrBridge
            || _ecsIrRole == EcsIrBridgeRole.Offline
            || !peer.IsValid)
        {
            return;
        }
        uint status = _ecsIrBridge!.PeerConnected(peer.Raw);
        NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_peer_connected");
    }

    private void NotifyEcsIrPeerDisconnected(ClientId peer)
    {
        if (!DrivesEcsIrBridge
            || _ecsIrRole == EcsIrBridgeRole.Offline
            || !peer.IsValid)
        {
            return;
        }
        uint status = _ecsIrBridge!.PeerDisconnected(peer.Raw);
        NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_peer_disconnected");
    }

    private uint PushEcsIrInbound(ClientId peer, ReadOnlySpan<byte> payload)
    {
        if (!DrivesEcsIrBridge || _ecsIrRole == EcsIrBridgeRole.Offline)
            return (uint)NetError.NotConnected;
        if (!peer.IsValid)
            return (uint)NetError.NotConnected;
        return _ecsIrBridge!.PushInbound(peer.Raw, payload);
    }

    private void DrainEcsIrInbound()
    {
        if (_ecsIrInbox is null
            || !DrivesEcsIrBridge
            || _ecsIrRole == EcsIrBridgeRole.Offline)
        {
            return;
        }

        if (_pendingEcsIrInbound is not null)
        {
            uint pendingStatus = PushEcsIrInbound(
                _pendingEcsIrInbound.Peer,
                _pendingEcsIrInbound.Payload.AsSpan(0, _pendingEcsIrInbound.Length));
            if (IsEcsIrIngressBackpressure(pendingStatus))
                return;
            PendingEcsIrInbound pending = _pendingEcsIrInbound;
            _pendingEcsIrInbound = null;
            ArrayPool<byte>.Shared.Return(pending.Payload);
            if (pendingStatus != (uint)NetError.None
                && pendingStatus != (uint)NetError.NotConnected)
            {
                NetStatus.ThrowIfError(pendingStatus, "acacia_net_ecs_ir_push_inbound");
            }
        }

        for (int record = 0; record < MaxEcsIrOutboundBatchesPerPump; record++)
        {
            if (!_ecsIrInbox.TryDrainOne(out ClientId peer, out byte[]? payload, out int length))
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
        status == (uint)NetError.Backpressure
        || status == (uint)NetError.WorldUnavailable;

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
            if (payloadLength < 0
                || payloadLength > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            {
                throw new BadImageFormatException(
                    "The ECS IR replication bridge returned an invalid outbound payload length.");
            }

            byte[] payload = ArrayPool<byte>.Shared.Rent(Math.Max(1, payloadLength));
            try
            {
                uint leaseStatus = _ecsIrBridge.LeaseOutbound(
                    payload,
                    payloadLength,
                    out FfiReplicationBridgeLease lease);
                NetStatus.ThrowIfError(leaseStatus, "acacia_net_ecs_ir_outbound_lease");
                if (lease.LeaseId == 0
                    || lease.PayloadLen != payloadLength
                    || lease.Reserved != 0)
                {
                    if (lease.LeaseId != 0)
                        CompleteEcsIrOutbound(lease.LeaseId, accepted: false);
                    throw new BadImageFormatException(
                        "The ECS IR replication bridge returned an invalid outbound lease.");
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
                        new ClientId(lease.Peer),
                        _ecsIrMessageTypeId,
                        ChannelKind.ReliableOrdered,
                        payload.AsSpan(0, payloadLength));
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
            uint status = _ecsIrBridge!.LeaseDisconnect(
                out FfiReplicationBridgeDisconnectLease lease);
            NetStatus.ThrowIfError(status, "acacia_net_ecs_ir_disconnect_lease");
            if (lease.RequestId == 0 && lease.Peer == 0)
                return;
            if (lease.RequestId == 0 || lease.Peer == 0)
            {
                if (lease.RequestId != 0)
                    CompleteEcsIrDisconnect(lease.RequestId, accepted: false);
                throw new BadImageFormatException(
                    "The ECS IR replication bridge returned an invalid disconnect lease.");
            }

            try
            {
                _backend.Disconnect(new ClientId(lease.Peer));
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

    public uint SendRaw(ClientId targetClient, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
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
            ClientId serverConnection;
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
        if (_disposed) throw new ObjectDisposedException(nameof(NetSession));
    }

    private NetworkOperationAdmission EnterNetworkOperation()
    {
        lock (_stateLock)
        {
            if (_managedPlayClosing)
            {
                throw new InvalidOperationException(
                    "Network session operations are unavailable during managed play shutdown.");
            }
            checked
            {
                _activeNetworkOperations++;
            }
            return new NetworkOperationAdmission(this);
        }
    }

    private bool TryEnterNetworkOperation(out NetworkOperationAdmission admission)
    {
        lock (_stateLock)
        {
            if (_managedPlayClosing)
            {
                admission = default;
                return false;
            }
            checked
            {
                _activeNetworkOperations++;
            }
            admission = new NetworkOperationAdmission(this);
            return true;
        }
    }

    private void ExitNetworkOperation()
    {
        lock (_stateLock)
        {
            _activeNetworkOperations--;
            if (_activeNetworkOperations == 0)
                Monitor.PulseAll(_stateLock);
        }
    }

    private readonly struct NetworkOperationAdmission : IDisposable
    {
        private readonly NetSession? _owner;

        internal NetworkOperationAdmission(NetSession owner)
        {
            _owner = owner;
        }

        public void Dispose()
        {
            _owner?.ExitNetworkOperation();
        }
    }

    // -----------------------------------------------------------------------
    // IDisposable.
    // -----------------------------------------------------------------------

    public void Dispose()
    {
        if (_disposed) return;
        if (!TryEnterNetworkOperation(out NetworkOperationAdmission admission))
            return;
        uint standaloneDestroyStatus = 0;
        using (admission)
        {
        if (_standaloneHandle != 0
            && Environment.CurrentManagedThreadId != _standaloneOwnerThreadId)
        {
            throw new InvalidOperationException(
                "Standalone network sessions must be disposed on the thread that created them.");
        }
        if (_standaloneHandle != 0)
        {
            DeactivateEcsIrBridge(abandonIfWorldUnavailable: true);
            try { DrainPendingForDispose(); } catch { /* best-effort */ }
            standaloneDestroyStatus = NativeMethods.acacia_net_standalone_destroy(
                ref _standaloneHandle);
            if (_standaloneHandle != 0)
            {
                NetStatus.ThrowIfError(
                    standaloneDestroyStatus,
                    "acacia_net_standalone_destroy");
                throw new BadImageFormatException(
                    "acacia_net_standalone_destroy returned success without consuming the standalone handle.");
            }
            _standaloneOwnerThreadId = 0;
            if (_backend is NativeNetBackend standaloneNative)
                standaloneNative.AbandonAfterNativeStop();
            lock (_stateLock)
            {
                SetCachedLocalClientId(-1);
                _connections.Clear();
                _connectionsView = null;
                _serverConnection = ClientId.None;
                _pendingServerConnection = ClientId.None;
                _backendActive = false;
                _stopping = false;
                _isServer = false;
                _isClient = false;
                _isHost = false;
            }
        }
        else
        {
            if (!TryStopForDispose())
                return;
            if (_backend is NativeNetBackend native)
                native.AbandonAfterNativeStop();
            else
            {
                try
                {
                    _backend.Dispose();
                }
                catch
                {
                    return;
                }
                if (_backend is ManagedWebSocketNetBackend managed
                    && !managed.WaitForPlayExitQuiescence())
                {
                    return;
                }
            }
        }
        ClearLocalDeliveries();
        _disposed = true;
        NetPump.Unregister(this);
        ClearEventHandlers();
        lock (_inboxes) _inboxes.Clear();
        // W10 fix #10: drop the cached local id on dispose.
        SetCachedLocalClientId(-1);
        }
        NetStatus.ThrowIfError(standaloneDestroyStatus, "acacia_net_standalone_destroy");
    }

    private bool TryStopForDispose()
    {
        for (int attempt = 0; attempt < 2; attempt++)
        {
            try
            {
                StopCore();
                return true;
            }
            catch
            {
                bool transportCleanupPending;
                lock (_stateLock)
                {
                    transportCleanupPending = _backendActive
                        || _stopping
                        || _isServer
                        || _isClient
                        || _connections.Count != 0;
                }
                if (attempt == 0 && transportCleanupPending)
                    continue;
            }

            try
            {
                DeactivateEcsIrBridge(abandonIfWorldUnavailable: true);
            }
            catch
            {
                return false;
            }

            lock (_stateLock)
            {
                return !_backendActive
                    && !_stopping
                    && !_isServer
                    && !_isClient
                    && _connections.Count == 0
                    && !_ecsIrDeactivationPending
                    && _ecsIrRole == EcsIrBridgeRole.Offline;
            }
        }
        return false;
    }

    internal bool AbandonForPlayExit()
    {
        if (!_disposed)
        {
            _disposed = true;
            NetPump.Unregister(this);

            ClearEventHandlers();
            lock (_inboxes)
                _inboxes.Clear();
            lock (_registeredSendTypes)
                _registeredSendTypes.Clear();
            ClearLocalDeliveries();
            ClearPendingEcsIrInbound();
            _ecsIrInbox = null;
            _ecsIrMessageTypeId = 0;
            _ecsIrRole = EcsIrBridgeRole.Offline;
            _pendingEcsIrRole = null;
            _ecsIrDeactivationPending = false;

            lock (_stateLock)
            {
                SetCachedLocalClientId(-1);
                _connections.Clear();
                _connectionsView = null;
                _serverConnection = ClientId.None;
                _pendingServerConnection = ClientId.None;
                _backendActive = false;
                _stopping = false;
                _isServer = false;
                _isClient = false;
                _isHost = false;
            }
        }

        if (_standaloneHandle != 0)
        {
            _standaloneHandle = 0;
            _standaloneOwnerThreadId = 0;
        }

        try
        {
            if (_backend is NativeNetBackend native)
                native.AbandonAfterNativeStop();
            else
                _backend.Dispose();
        }
        catch
        {
            return false;
        }
        return true;
    }

    internal bool QuiesceManagedBackendForPlayExit()
    {
        if (_disposed)
            return true;
        bool nativeBackend;
        lock (_stateLock)
        {
            _managedPlayClosing = true;
#if ACACIA_BROWSER
            if (_activeNetworkOperations != 0)
                return false;
#else
            while (_activeNetworkOperations != 0)
                Monitor.Wait(_stateLock);
#endif
            nativeBackend = _backend is NativeNetBackend;
            if (nativeBackend)
            {
                SetCachedLocalClientId(-1);
                _connections.Clear();
                _connectionsView = null;
                _serverConnection = ClientId.None;
                _pendingServerConnection = ClientId.None;
                _backendActive = false;
                _stopping = false;
                _isServer = false;
                _isClient = false;
                _isHost = false;
            }
        }
        if (nativeBackend)
        {
            ClearLocalDeliveries();
            return true;
        }
        try
        {
            StopCore();
        }
        catch
        {
            return false;
        }
        return _backend is not ManagedWebSocketNetBackend managed
            || managed.WaitForPlayExitQuiescence();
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
    private readonly record struct LocalIncoming(ulong TypeId, byte[] Payload);

    private sealed record PendingEcsIrInbound(ClientId Peer, byte[] Payload, int Length);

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
            int len = _session._backend.InboxLen(_typeId);
            if (len <= 0) return;

            // Pull up to `len` records. Use a managed buffer; the payload
            // pool accounts for the next queued record's exact size. The
            // retry handles a record arriving between the probes without
            // allowing an oversized record to remain at the head forever.
            int recordCap = len;
            int nextPayloadLen = ValidatePayloadLen(
                _session._backend.InboxNextPayloadLen(_typeId));
            long estimatedPayloadCap = Math.Max(2048L, (long)recordCap * 256L);
            int payloadCap = (int)Math.Min(
                NetworkPayloadLimits.MaxApplicationPayloadBytes,
                estimatedPayloadCap);
            payloadCap = Math.Max(payloadCap, nextPayloadLen);
            var records = ArrayPool<FfiRawIncoming>.Shared.Rent(recordCap);
            byte[] payload = ArrayPool<byte>.Shared.Rent(payloadCap);
            try
            {
                int payloadUsed = 0;
                int written;
                while (true)
                {
                    written = _session._backend.DrainInbox(
                        _typeId,
                        records,
                        recordCap,
                        payload,
                        payload.Length,
                        out payloadUsed);
                    if (written > 0)
                        break;

                    int required = ValidatePayloadLen(
                        _session._backend.InboxNextPayloadLen(_typeId));
                    if (required <= payload.Length)
                        return;

                    byte[] larger = ArrayPool<byte>.Shared.Rent(required);
                    ArrayPool<byte>.Shared.Return(payload);
                    payload = larger;
                }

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

        public bool TryDrainOne(
            out ClientId from,
            out byte[]? payload,
            out int payloadLength)
        {
            from = ClientId.None;
            payload = null;
            payloadLength = 0;
            if (_session._backend.InboxLen(_typeId) <= 0)
                return false;

            int required = ValidatePayloadLen(
                _session._backend.InboxNextPayloadLen(_typeId));
            FfiRawIncoming[] records = ArrayPool<FfiRawIncoming>.Shared.Rent(1);
            byte[]? buffer = ArrayPool<byte>.Shared.Rent(Math.Max(1, required));
            try
            {
                int written = _session._backend.DrainInbox(
                    _typeId,
                    records,
                    1,
                    buffer,
                    buffer.Length,
                    out int used);
                if (written == 0)
                    return false;
                if (written != 1 || used < 0 || used > buffer.Length)
                    throw new BadImageFormatException("The network inbox returned an invalid record count.");

                ref FfiRawIncoming record = ref records[0];
                ulong end = (ulong)record.PayloadOffset + record.PayloadLen;
                if (record.PayloadLen > int.MaxValue
                    || record.PayloadOffset > int.MaxValue
                    || end != (ulong)used)
                {
                    throw new BadImageFormatException("The network inbox returned an invalid payload range.");
                }
                if (record.PayloadOffset != 0 && record.PayloadLen != 0)
                    buffer.AsSpan((int)record.PayloadOffset, (int)record.PayloadLen).CopyTo(buffer);
                from = new ClientId(record.From);
                payloadLength = (int)record.PayloadLen;
                payload = buffer;
                buffer = null;
                return true;
            }
            finally
            {
                ArrayPool<FfiRawIncoming>.Shared.Return(records);
                if (buffer is not null)
                    ArrayPool<byte>.Shared.Return(buffer);
            }
        }

        private static int ValidatePayloadLen(int payloadLen)
        {
            if (payloadLen < 0
                || payloadLen > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            {
                throw new NetException(
                    "Network inbox payload exceeds the application payload limit.",
                    NetError.FrameTooLarge);
            }
            return payloadLen;
        }

        public void DispatchLocal(ReadOnlySpan<byte> payload)
        {
            IRawDispatcher[] snapshot;
            lock (_lock)
                snapshot = _dispatchers.ToArray();
            for (int i = 0; i < snapshot.Length; i++)
                snapshot[i].Dispatch(ClientId.None, payload);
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
            catch (Exception ex) when (!ScriptBridge.IsDispatchFatal(ex))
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
    private static readonly HashSet<NetSession> _sessions = new();
    private static readonly object _lock = new();

    public static void Register(NetSession session)
    {
        lock (_lock)
            _sessions.Add(session);
    }

    public static void Unregister(NetSession session)
    {
        lock (_lock)
            _sessions.Remove(session);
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
            snapshot = _sessions.ToArray();
        }

        foreach (var session in snapshot)
        {
            try
            {
                session.DrainEvents();
                session.DrainInboxes();
            }
            catch (Exception ex) when (!ScriptBridge.IsDispatchFatal(ex))
            {
                Console.Error.WriteLine($"[Acacia.Net] Pump tick failed: {ex}");
            }
        }
    }

    internal static NetSession[] TakeAllForPlayExit()
    {
        lock (_lock)
        {
            NetSession[] live = _sessions.ToArray();
            _sessions.Clear();
            return live;
        }
    }

    internal static NetSession[] SnapshotForPlayExit()
    {
        lock (_lock)
            return _sessions.ToArray();
    }

    internal static bool IsEmpty
    {
        get
        {
            lock (_lock)
                return _sessions.Count == 0;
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
                len = NativeMethods.acacia_net_get_last_error((IntPtr)ptr, buffer.Length);
            }
            NativeMethods.acacia_net_clear_error();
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

    private static readonly ConditionalWeakTable<Type, Entry> _byType = new();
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
            Type messageType = typeof(T);
            _byType.Remove(messageType);
            _byType.Add(messageType, entry);
        }

        // Native send registration requires an active runtime/world pointer,
        // so it is performed by NetSession at send time rather than from this
        // generator-driven module initializer path.
    }

    public static ulong GetTypeId<T>() where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>()
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry. " +
                "Mark the type [NetMessage] and rebuild so the source generator emits its registration.");
        return entry.TypeId;
    }

    public static ChannelKind GetChannel<T>() where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>()
            ?? throw new InvalidOperationException(
                $"{typeof(T).FullName} was not registered with the network type registry.");
        return entry.Channel;
    }

    public static int EncodeBufferHint<T>() where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>();
        return entry?.EncodeBufferHint ?? 256;
    }

    public static int Encode<T>(in T value, Span<byte> destination)
        where T : struct, INetMessage
    {
        Entry? entry = GetEntry<T>()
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
        Entry? entry = GetEntry<T>();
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

    private static Entry? GetEntry<T>() where T : struct, INetMessage
    {
        return _byType.TryGetValue(typeof(T), out Entry? entry) ? entry : null;
    }
}
