// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

using System.Buffers;

namespace Acacia.Engine.Networking;

public sealed partial class NetSession
{
    // -----------------------------------------------------------------------
    // Internal helpers.
    // -----------------------------------------------------------------------

    internal bool CanReceiveNativeEngineEvent =>
        !_disposed
        && _backend is NativeNetBackend
        && CanPumpOnCurrentThread
        && (_backendActive || _standaloneHandle != 0);

    private void DispatchManagedEvents(ReadOnlySpan<NetLifecycleEvent> events)
    {
        for (int i = 0; i < events.Length; i++)
            ApplyLifecycleEvent(in events[i]);
    }

    internal static NetLifecycleEvent DecodeEngineEvent(in FfiEngineEvent evt, ReadOnlySpan<byte> payload) =>
        evt.EventId switch
        {
            EngineEventId.NetConnected => new NetLifecycleEvent(
                NetLifecycleEventKind.Connected,
                new ConnectionId(evt.SourceId),
                evt.Flags != 0,
                0
            ),
            EngineEventId.NetDisconnected => new NetLifecycleEvent(
                NetLifecycleEventKind.Disconnected,
                new ConnectionId(evt.SourceId),
                evt.Flags != 0,
                checked((byte)evt.U320),
                payload.IsEmpty ? string.Empty : new ArenaSpanReader(payload).ReadString()
            ),
            EngineEventId.NetError => new NetLifecycleEvent(
                NetLifecycleEventKind.Error,
                new ConnectionId(evt.SourceId),
                evt.Flags != 0,
                0,
                payload.IsEmpty ? string.Empty : new ArenaSpanReader(payload).ReadString()
            ),
            _ => throw new InvalidOperationException($"Unknown net engine event id 0x{evt.EventId:X4}."),
        };

    internal void ApplyLifecycleEvent(in NetLifecycleEvent ev)
    {
        switch (ev.Kind)
        {
            case NetLifecycleEventKind.Connected:
            {
                var client = ev.Connection;
                bool isClientRole;
                lock (_stateLock)
                {
                    _connections.Add(client);
                    _connectionsView = null;
                    isClientRole = _isClient && !_isServer;
                    if (isClientRole)
                    {
                        if (!_pendingServerConnection.IsValid || _pendingServerConnection != client)
                        {
                            throw new InvalidOperationException(
                                "Authenticated server connection did not match the pending dial."
                            );
                        }
                        _pendingServerConnection = ConnectionId.None;
                        _serverConnection = client;
                    }
                }
                if (isClientRole && !TryPublishLocalClientId())
                {
                    FailClientIdentityPublication(client);
                    return;
                }
                NotifyReplicationPeerConnected(client);
                RaiseClientConnected(client);
                break;
            }
            case NetLifecycleEventKind.Disconnected:
            {
                var client = ev.Connection;
                bool clearLocal;
                bool upstreamDisconnected;
                lock (_stateLock)
                {
                    clearLocal = _isClient && !_isServer;
                    upstreamDisconnected = clearLocal && _serverConnection == client;
                    if (clearLocal && _pendingServerConnection == client)
                    {
                        _pendingServerConnection = ConnectionId.None;
                        upstreamDisconnected = true;
                    }
                    if (upstreamDisconnected)
                        SetCachedLocalClientId(0);
                    _connections.Remove(client);
                    _connectionsView = null;
                    if (_serverConnection == client)
                        _serverConnection = ConnectionId.None;
                    if (upstreamDisconnected)
                    {
                        _isClient = false;
                        _isHost = false;
                    }
                }
                NotifyReplicationPeerDisconnected(client);
                if (upstreamDisconnected)
                    StopBackendAfterClientTerminalEvent();
                RaiseClientDisconnected(client, DisconnectReason.FromCode(ev.DisconnectReason, ev.Detail));
                break;
            }
            case NetLifecycleEventKind.Error:
            {
                var client = ev.HasConnection ? ev.Connection : ConnectionId.None;
                SetLastErrorDetail(ev.Detail, ev.DetailTruncated);
                ResetClientRoleAfterError(client);
                RaiseConnectionError(client, new NetError.Transport(ev.Detail));
                break;
            }
        }
    }

    private void ObserveSessionStatus()
    {
        if (_backend is not NativeNetBackend)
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
            newlyDropped =
                generationChanged || status.EngineEventsDropped < _engineEventsDropped
                    ? status.EngineEventsDropped
                    : status.EngineEventsDropped - _engineEventsDropped;
            refreshConnections = newlyDropped != 0;
            _nativeGeneration = status.Generation;
            _engineEventsDropped = status.EngineEventsDropped;
            _managedEventsDropped = 0;
            stopped = status.State == 0;

            if (stopped)
            {
                SetCachedLocalClientId(0);
                _backendActive = false;
                _isServer = false;
                _isClient = false;
                _isHost = false;
                _serverConnection = ConnectionId.None;
                _pendingServerConnection = ConnectionId.None;
                refreshConnections = _connections.Count != 0;
            }
        }

        if (refreshConnections)
            ReconcileConnections(_backend.ConnectionsSnapshot());
        if (stopped)
            DeactivateReplicationBridge();
        if (newlyDropped == 0)
            return;

        string detail = $"Engine network event queue dropped {newlyDropped} oldest lifecycle event(s).";
        SetLastErrorDetail(detail, truncated: false);
        RaiseConnectionError(ConnectionId.None, new NetError.Backpressure());
    }

    private void ObserveManagedBackendStatus()
    {
        ulong dropped = _backend.DroppedEventCount;
        ulong newlyDropped;
        lock (_stateLock)
        {
            newlyDropped = dropped < _managedEventsDropped ? dropped : dropped - _managedEventsDropped;
            _managedEventsDropped = dropped;
            _engineEventsDropped = 0;
        }
        if (newlyDropped == 0)
            return;

        ReconcileConnections(_backend.ConnectionsSnapshot());
        string detail =
            $"Managed WebSocket event queue dropped {newlyDropped} newest lifecycle event(s); connection state was "
            + "reconciled.";
        SetLastErrorDetail(detail, truncated: false);
        RaiseConnectionError(ConnectionId.None, new NetError.Backpressure());
    }

    private void ReconcileConnections(IReadOnlyCollection<ConnectionId> connections)
    {
        ConnectionId[] removed;
        ConnectionId[] added;
        bool publishLocalClientId = false;
        bool stopClientBackend = false;
        ConnectionId publishedServerConnection = ConnectionId.None;
        lock (_stateLock)
        {
            var next = new HashSet<ConnectionId>(connections);
            removed = _connections.Where(connection => !next.Contains(connection)).ToArray();
            added = next.Where(connection => !_connections.Contains(connection)).ToArray();

            if (_isClient && !_isServer)
            {
                ConnectionId upstream = _serverConnection.IsValid ? _serverConnection : _pendingServerConnection;
                if (!upstream.IsValid)
                {
                    if (next.Count != 0)
                    {
                        throw new InvalidOperationException("Authenticated server connection has no pending dial.");
                    }
                }
                else if (next.Contains(upstream))
                {
                    if (!_serverConnection.IsValid)
                    {
                        _pendingServerConnection = ConnectionId.None;
                        _serverConnection = upstream;
                        publishLocalClientId = true;
                        publishedServerConnection = upstream;
                    }
                }
                else if (next.Count != 0)
                {
                    throw new InvalidOperationException(
                        "Authenticated server connection did not match the pending dial."
                    );
                }
                else
                {
                    SetCachedLocalClientId(0);
                    _serverConnection = ConnectionId.None;
                    _pendingServerConnection = ConnectionId.None;
                    _isClient = false;
                    _isHost = false;
                    stopClientBackend = true;
                }
            }

            _connections.Clear();
            foreach (ConnectionId connection in next)
                _connections.Add(connection);
            _connectionsView = null;
        }
        if (publishLocalClientId && !TryPublishLocalClientId())
        {
            FailClientIdentityPublication(publishedServerConnection);
            return;
        }
        foreach (ConnectionId connection in removed)
            NotifyReplicationPeerDisconnected(connection);
        foreach (ConnectionId connection in added)
            NotifyReplicationPeerConnected(connection);
        if (stopClientBackend)
            StopBackendAfterClientTerminalEvent();
    }

    private bool TryPublishLocalClientId()
    {
        ConnectionId local = _backend.LocalClientId;
        if (!local.IsValid)
            return false;
        SetCachedLocalClientId(local.Raw);
        return true;
    }

    private void FailClientIdentityPublication(ConnectionId client)
    {
        const string Detail = "Authenticated client connection lost its authoritative identity before publication.";
        SetLastErrorDetail(Detail, truncated: false);
        ResetClientRoleAfterError(client);
        RaiseConnectionError(client, new NetError.Transport(Detail));
    }

    private void SetLastErrorDetail(string detail, bool truncated)
    {
        lock (_stateLock)
        {
            _lastErrorDetail = detail;
            _lastErrorDetailTruncated = truncated;
        }
    }

    private void ResetClientRoleAfterError(ConnectionId client)
    {
        bool resetLocalId = false;
        lock (_stateLock)
        {
            if (!_isClient || (_serverConnection != client && _pendingServerConnection != client))
                return;
            resetLocalId = !_isServer;
            if (resetLocalId)
                SetCachedLocalClientId(0);
            _connections.Remove(client);
            _connectionsView = null;
            _serverConnection = ConnectionId.None;
            _pendingServerConnection = ConnectionId.None;
            _isClient = false;
            _isHost = false;
        }
        if (resetLocalId)
        {
            NotifyReplicationPeerDisconnected(client);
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
        DeactivateReplicationBridge();
    }
}
