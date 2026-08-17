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
}
