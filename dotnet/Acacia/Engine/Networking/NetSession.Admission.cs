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
    private NetworkOperationAdmission EnterNetworkOperation()
    {
        lock (_stateLock)
        {
            if (_managedPlayClosing)
            {
                throw new InvalidOperationException(
                    "Network session operations are unavailable during managed play shutdown."
                );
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
        if (_disposed)
            return;
        if (!TryEnterNetworkOperation(out NetworkOperationAdmission admission))
            return;
        uint standaloneDestroyStatus = 0;
        using (admission)
        {
#if !ACACIA_BROWSER
            if (_standaloneHandle != 0 && System.Environment.CurrentManagedThreadId != _standaloneOwnerThreadId)
            {
                throw new InvalidOperationException(
                    "Standalone network sessions must be disposed on the thread that created them."
                );
            }
#endif
            if (_standaloneHandle != 0)
            {
                DeactivateReplicationBridge(abandonIfWorldUnavailable: true);
                try
                {
                    DrainPendingForDispose();
                }
                catch
                { /* best-effort */
                }
                unsafe
                {
                    fixed (ulong* handlePtr = &_standaloneHandle)
                    {
                        standaloneDestroyStatus = NativeMethods.acacia_net_standalone_destroy((IntPtr)handlePtr);
                    }
                }
                if (_standaloneHandle != 0)
                {
                    NetStatus.ThrowIfError(standaloneDestroyStatus, "acacia_net_standalone_destroy");
                    throw new BadImageFormatException(
                        "acacia_net_standalone_destroy returned success without consuming the standalone handle."
                    );
                }
                if (_backend is NativeNetBackend standaloneNative)
                    standaloneNative.AbandonAfterNativeStop();
                lock (_stateLock)
                {
                    SetCachedLocalClientId(0);
                    _connections.Clear();
                    _connectionsView = null;
                    _serverConnection = ConnectionId.None;
                    _pendingServerConnection = ConnectionId.None;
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
                    if (_backend is ManagedWebSocketNetBackend managed && !managed.WaitForPlayExitQuiescence())
                    {
                        return;
                    }
                }
            }
            ClearLocalDeliveries();
            _disposed = true;
            NetPump.Unregister(this);
            ClearEventHandlers();
            lock (_inboxes)
                _inboxes.Clear();
            // Drop the cached local id on dispose.
            SetCachedLocalClientId(0);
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
                    transportCleanupPending =
                        _backendActive || _stopping || _isServer || _isClient || _connections.Count != 0;
                }
                if (attempt == 0 && transportCleanupPending)
                    continue;
            }

            try
            {
                DeactivateReplicationBridge(abandonIfWorldUnavailable: true);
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
                    && !_replicationDeactivationPending
                    && _replicationRole == ReplicationBridgeRole.Offline;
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
            ClearPendingReplicationInbound();
            _replicationInbox = null;
            _replicationMessageTypeId = 0;
            _replicationRole = ReplicationBridgeRole.Offline;
            _pendingReplicationRole = null;
            _replicationDeactivationPending = false;

            lock (_stateLock)
            {
                SetCachedLocalClientId(0);
                _connections.Clear();
                _connectionsView = null;
                _serverConnection = ConnectionId.None;
                _pendingServerConnection = ConnectionId.None;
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
                SetCachedLocalClientId(0);
                _connections.Clear();
                _connectionsView = null;
                _serverConnection = ConnectionId.None;
                _pendingServerConnection = ConnectionId.None;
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
        return _backend is not ManagedWebSocketNetBackend managed || managed.WaitForPlayExitQuiescence();
    }

    internal void ResumeManagedPlayGeneration()
    {
        lock (_stateLock)
        {
            _managedPlayClosing = false;
        }
    }
}
