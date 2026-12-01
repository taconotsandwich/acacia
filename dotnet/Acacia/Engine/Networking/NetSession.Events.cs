// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

using System.Buffers;
using System.Text;

namespace Acacia.Engine.Networking;

public sealed partial class NetSession {

    // -----------------------------------------------------------------------
    // Internal helpers.
    // -----------------------------------------------------------------------

    internal bool CanReceiveNativeEngineEvent =>
        !_disposed && _backend is NativeNetBackend && CanPumpOnCurrentThread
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
                new ClientId(evt.SourceId),
                evt.Flags != 0,
                0),
            EngineEventId.NetDisconnected => new NetLifecycleEvent(
                NetLifecycleEventKind.Disconnected,
                new ClientId(evt.SourceId),
                evt.Flags != 0,
                checked((byte)evt.U320),
                payload.IsEmpty ? string.Empty : new ArenaSpanReader(payload).ReadString()),
            EngineEventId.NetError => new NetLifecycleEvent(
                NetLifecycleEventKind.Error,
                new ClientId(evt.SourceId),
                evt.Flags != 0,
                0,
                payload.IsEmpty ? string.Empty : new ArenaSpanReader(payload).ReadString()),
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
                                _pendingServerConnection = ClientId.None;
                                upstreamDisconnected = true;
                            }
                            if (upstreamDisconnected)
                                SetCachedLocalClientId(0);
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
                case NetLifecycleEventKind.Error:
                    {
                        var client = ev.HasConnection ? ev.Connection : ClientId.None;
                        SetLastErrorDetail(ev.Detail, ev.DetailTruncated);
                        ResetClientRoleAfterError(client);
                        RaiseConnectionError(client, NetError.Transport);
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
            newlyDropped = generationChanged || status.EngineEventsDropped < _engineEventsDropped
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

        string detail = $"Engine network event queue dropped {newlyDropped} oldest lifecycle event(s).";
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
                    SetCachedLocalClientId(0);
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
        SetCachedLocalClientId(local.Raw);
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
                SetCachedLocalClientId(0);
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
}
