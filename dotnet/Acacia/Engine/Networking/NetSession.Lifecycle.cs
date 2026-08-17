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

public sealed partial class NetSession {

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
}
