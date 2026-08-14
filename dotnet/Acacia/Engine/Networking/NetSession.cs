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

namespace Acacia.Engine.Networking;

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
public sealed partial class NetSession : IDisposable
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
}
