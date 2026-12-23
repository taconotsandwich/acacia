// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

namespace Acacia.Engine.Networking;

/// <summary>
/// A managed networking session. Most games use the world-owned default view
/// through <see cref="Network"/>. Sessions from <see cref="Create"/> own
/// independent managed transports and reject native QUIC; use
/// <see cref="CreateStandalone()"/> for an isolated native harness world.
/// </summary>
public sealed partial class NetSession : IDisposable
{
    // -----------------------------------------------------------------------
    // State (per session). All FFI calls today share the singleton `Net`
    // resource installed by `NetPlugin::build`. The session abstraction
    // matters for the *managed* surface: subscriptions, event subscribers,
    // and pumps are partitioned by `NetSession` instance even though the
    // wire is shared until the engine grows multi-resource support.
    // -----------------------------------------------------------------------

    private readonly bool _allowsNativeQuic;
    private readonly IReplicationBridge? _replicationBridge;
    private bool _disposed;

    private bool _isServer;
    private bool _isClient;
    private bool _isHost;
    private INetBackend _backend;
    private bool _backendActive;
    private bool _stopping;
    private bool _managedPlayClosing;
    private int _activeNetworkOperations;
    private ConnectionId _serverConnection = ConnectionId.None;
    private ConnectionId _pendingServerConnection = ConnectionId.None;
    private string _lastErrorDetail = "";
    private bool _lastErrorDetailTruncated;
    private ulong _nativeGeneration;
    private ulong _engineEventsDropped;
    private ulong _managedEventsDropped;
    private readonly NetLifecycleEvent[] _managedDrainBuffer = new NetLifecycleEvent[16];

    // W8.5 fix A2: when non-zero, this is the handle returned by
    // `acacia_net_standalone_create`; Dispose calls
    // `acacia_net_standalone_destroy` on it.
    private ulong _standaloneHandle;
#if !ACACIA_BROWSER
    private int _standaloneOwnerThreadId;

    internal bool CanPumpOnCurrentThread =>
        _standaloneOwnerThreadId == 0 || _standaloneOwnerThreadId == System.Environment.CurrentManagedThreadId;
#else
    internal bool CanPumpOnCurrentThread => true;
#endif

    private readonly HashSet<ConnectionId> _connections = new();
    private IReadOnlyCollection<ConnectionId>? _connectionsView;

    private readonly object _stateLock = new();
    private readonly object _eventLock = new();

    // Interlocked operates on signed storage; the bits hold the full u64 id.
    // Zero is unpublished and also represents the local server participant.
    private long _cachedLocalClientId;

    // Typed-message dispatch table. The source generator emits per-type
    // entries via `OnMessage<T>` at startup; subscribers fire in registration
    // order each tick.
    private readonly Dictionary<ulong, RawInbox> _inboxes = new();
    private readonly Dictionary<ulong, ChannelKind> _registeredSendTypes = new();
    private ReplicationBridgeRole _replicationRole;
    private ReplicationBridgeRole? _pendingReplicationRole;
    private bool _replicationDeactivationPending;
    private ulong _replicationMessageTypeId;
    private RawInbox? _replicationInbox;
    private PendingReplicationInbound? _pendingReplicationInbound;

    internal const int MaxReplicationOutboundBatchesPerPump = 1024;

    internal const int MaxLocalDeliveryCount = 1024;
    internal const int MaxLocalDeliveryBytes = NetworkPayloadLimits.MaxApplicationPayloadBytes;
    private readonly object _localDeliveryLock = new();
    private readonly Queue<LocalIncoming> _localDeliveries = new();
    private int _localDeliveryBytes;

    /// <summary>Raised once per accepted remote peer.</summary>
    private Action<ConnectionId>? _clientConnected;
    public event Action<ConnectionId> ClientConnected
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
    private Action<ConnectionId, DisconnectReason>? _clientDisconnected;
    public event Action<ConnectionId, DisconnectReason> ClientDisconnected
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
    private Action<ConnectionId, NetError>? _connectionError;
    public event Action<ConnectionId, NetError> ConnectionError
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

    private void RaiseClientConnected(ConnectionId client)
    {
        Action<ConnectionId>? callback;
        lock (_eventLock)
            callback = _clientConnected;
        callback?.Invoke(client);
    }

    private void RaiseClientDisconnected(ConnectionId client, DisconnectReason reason)
    {
        Action<ConnectionId, DisconnectReason>? callback;
        lock (_eventLock)
            callback = _clientDisconnected;
        callback?.Invoke(client, reason);
    }

    private void RaiseConnectionError(ConnectionId client, NetError error)
    {
        Action<ConnectionId, NetError>? callback;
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
            allowsNativeQuic ? NativeReplicationBridge.Instance : null
        ) { }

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
        IReplicationBridge? replicationBridge = null
    )
    {
        ArgumentNullException.ThrowIfNull(backend);
        _allowsNativeQuic = allowsNativeQuic;
        _backend = backend;
        _replicationBridge = replicationBridge;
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
        throw new PlatformNotSupportedException("Browser builds do not support standalone native network sessions.");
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
        session._standaloneOwnerThreadId = System.Environment.CurrentManagedThreadId;
        NetPump.Register(session);
        return session;
#endif
    }

    public static NetSession CreateStandalone(NetworkServerOptions options)
    {
#if ACACIA_BROWSER
        throw new PlatformNotSupportedException("Browser builds do not support standalone native network sessions.");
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
}
