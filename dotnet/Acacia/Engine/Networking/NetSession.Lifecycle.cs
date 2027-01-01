// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

namespace Acacia.Engine.Networking;

public sealed partial class NetSession
{
    /// <summary>
    /// Drive one schedule tick. Standalone sessions need this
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
#if !ACACIA_BROWSER
            if (_standaloneHandle != 0)
            {
                uint status = NativeMethods.acacia_net_standalone_tick(_standaloneHandle);
                NetStatus.ThrowIfError(status, "acacia_net_standalone_tick");
                EngineEventDispatcher.DrainAndDispatchStandalone(EngineEventBlock.NetMask);
            }
#endif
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
            UseBackend(options.Transport, authority: true);
            PrepareReplicationTransport();
            RebindBackendRegistrations();
            _backend.Listen(options);
            lock (_stateLock)
            {
                _backendActive = true;
                _isServer = true;
            }
            ActivateReplicationBridge(ReplicationBridgeRole.Server);
            SetCachedLocalClientId(0);
        }
        catch
        {
            ResetAfterStartFailure();
            throw;
        }
        if (options.DevelopmentCertificate is { } certificate)
            NetworkLaunch.PublishPin(certificate);
#endif
    }

    /// <summary>Connect to a server using an explicit transport endpoint.</summary>
    public ConnectionId StartClient(NetworkClientOptions options)
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(options);
        EnsureInactiveForStart();
        try
        {
            UseBackend(options.Endpoint.Transport);
            PrepareReplicationTransport();
            RebindBackendRegistrations();
            SetCachedLocalClientId(0);
            ConnectionId upstream = _backend.Connect(options);
            lock (_stateLock)
            {
                _backendActive = true;
                _pendingServerConnection = upstream;
                _serverConnection = ConnectionId.None;
                _isClient = true;
            }
            ActivateReplicationBridge(ReplicationBridgeRole.Client);
            return upstream;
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
            UseBackend(options.Transport, authority: true);
            PrepareReplicationTransport();
            RebindBackendRegistrations();
            if (_backend is NativeNetBackend nativeBackend)
                nativeBackend.Host(options);
            else
                _backend.Listen(options);
            lock (_stateLock)
            {
                _backendActive = true;
                _isServer = true;
                _isClient = true;
                _isHost = true;
                _serverConnection = ConnectionId.None;
                _pendingServerConnection = ConnectionId.None;
            }
            ActivateReplicationBridge(ReplicationBridgeRole.Host);
            SetCachedLocalClientId(0);
        }
        catch
        {
            ResetAfterStartFailure();
            throw;
        }
        if (options.DevelopmentCertificate is { } certificate)
            NetworkLaunch.PublishPin(certificate);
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
        ConnectionId[] toClose;
        bool retryReplicationDeactivation;
        lock (_stateLock)
        {
            retryReplicationDeactivation =
                _replicationDeactivationPending
                && !_backendActive
                && !_isServer
                && !_isClient
                && _connections.Count == 0
                && !_stopping;
            if (retryReplicationDeactivation)
            {
                toClose = Array.Empty<ConnectionId>();
            }
            else
            {
                if (
                    !_backendActive
                    && !_isServer
                    && !_isClient
                    && _connections.Count == 0
                    && !_stopping
                    && !_replicationDeactivationPending
                )
                {
                    return;
                }
                _stopping = true;
                toClose = new ConnectionId[_connections.Count];
                _connections.CopyTo(toClose);
            }
        }
        if (retryReplicationDeactivation)
        {
            DeactivateReplicationBridge();
            ClearLocalDeliveries();
            SetCachedLocalClientId(0);
            return;
        }
        foreach (var c in toClose)
        {
            try
            {
                _backend.Disconnect(c);
            }
            catch (NetException exception) when (exception.Error is NetError.NotConnected)
            {
                // A previous Stop attempt may have closed the transport peer
                // before bridge notification or backend shutdown failed.
            }
            NotifyReplicationPeerDisconnected(c);
        }
        _backend.Stop();
        lock (_stateLock)
        {
            SetCachedLocalClientId(0);
            _connections.Clear();
            _connectionsView = null;
            _serverConnection = ConnectionId.None;
            _pendingServerConnection = ConnectionId.None;
            _backendActive = false;
            _isServer = false;
            _isClient = false;
            _isHost = false;
            _stopping = false;
        }
        DeactivateReplicationBridge();
        ClearLocalDeliveries();
    }

    private void EnsureInactiveForStart()
    {
        lock (_stateLock)
        {
            if (
                _backendActive
                || _stopping
                || _replicationDeactivationPending
                || _isServer
                || _isClient
                || _connections.Count != 0
            )
                throw new InvalidOperationException(
                    "Network session is already active. Stop it before starting another role."
                );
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
            SetCachedLocalClientId(0);
            _connections.Clear();
            _connectionsView = null;
            _serverConnection = ConnectionId.None;
            _pendingServerConnection = ConnectionId.None;
            _backendActive = !stopped;
            _stopping = !stopped;
            _isServer = false;
            _isClient = false;
            _isHost = false;
        }
        ClearLocalDeliveries();
        ClearPendingReplicationInbound();
    }

    // -----------------------------------------------------------------------
    // State queries.
    // -----------------------------------------------------------------------

    public bool IsServer
    {
        get
        {
            lock (_stateLock)
                return _isServer;
        }
    }

    public bool IsClient
    {
        get
        {
            lock (_stateLock)
                return _isClient;
        }
    }

    public bool IsHost
    {
        get
        {
            lock (_stateLock)
                return _isHost;
        }
    }

    public bool IsStopping
    {
        get
        {
            lock (_stateLock)
                return _stopping || _replicationDeactivationPending;
        }
    }

    /// <summary>Detail carried by the most recently observed transport error.</summary>
    public string LastErrorDetail
    {
        get
        {
            lock (_stateLock)
                return _lastErrorDetail;
        }
    }
}
