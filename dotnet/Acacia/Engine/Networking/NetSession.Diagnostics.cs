// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

using System.Buffers;
using System.Collections.ObjectModel;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Networking;

public sealed partial class NetSession
{
    private NetStats _stats;

    /// <summary>Whether <see cref="LastErrorDetail"/> was truncated by the native ABI.</summary>
    public bool LastErrorDetailTruncated
    {
        get
        {
            lock (_stateLock)
                return _lastErrorDetailTruncated;
        }
    }

    /// <summary>Lifecycle events dropped from the engine-facing bounded queue.</summary>
    public long EngineEventsDropped
    {
        get
        {
            lock (_stateLock)
                return (long)_engineEventsDropped;
        }
    }

    /// <summary>Lifecycle events dropped from the managed-facing bounded queue.</summary>
    public long ManagedEventsDropped
    {
        get
        {
            lock (_stateLock)
                return (long)_managedEventsDropped;
        }
    }

    /// <summary>Latest engine-pump snapshot of the native runtime counters.</summary>
    public NetStats Stats
    {
        get
        {
            lock (_stateLock)
                return _stats;
        }
    }

    private void ObserveNetStats()
    {
        if (_backend is not NativeNetBackend)
        {
            lock (_stateLock)
                _stats = default;
            return;
        }

        FfiNetStats stats = default;
        unsafe
        {
            uint result = NativeMethods.acacia_net_session_stats((IntPtr)(&stats));
            if (result != 0)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return;
            }
        }

        lock (_stateLock)
        {
            _stats = new NetStats(
                (long)stats.ConnectCommands,
                (long)stats.CancelConnectCommands,
                (long)stats.DisconnectCommands,
                (long)stats.SendCommands,
                (long)stats.BroadcastCommands,
                (long)stats.CommandBackpressure,
                (long)stats.CommandByteBackpressure,
                (long)stats.CommandDisconnected,
                (long)stats.TransportErrors,
                (long)stats.ConnectionsOpened,
                (long)stats.ConnectionsClosed,
                (long)stats.FramesSent,
                (long)stats.BytesSent,
                (long)stats.TransportPayloadsReceived,
                (long)stats.BytesReceived,
                (long)stats.FramesReceived,
                (long)stats.FrameDecodeErrors,
                (long)stats.PartialFrames,
                (long)stats.UnknownMessageIds,
                (long)stats.RawMessagesRouted,
                (long)stats.RawInboxMessagesDropped,
                (long)stats.RawInboxBytesDropped,
                (long)stats.TypedMessagesRouted,
                (long)stats.TypedInboxMessagesDropped,
                (long)stats.TypedInboxBytesDropped,
                (long)stats.TypedDecodeErrors,
                (long)stats.TapMessagesDropped,
                (long)stats.TapBytesDropped
            );
        }
    }

    /// <summary>Snapshot of currently-known connections.</summary>
    public IReadOnlyCollection<ConnectionId> Connections
    {
        get
        {
            lock (_stateLock)
            {
                _connectionsView ??= new ReadOnlyCollection<ConnectionId>(new List<ConnectionId>(_connections));
                return _connectionsView;
            }
        }
    }

    /// <summary>
    /// What this session listens on, in listener order, each endpoint with the port the system gave it. Empty while
    /// no server or host runs, and in a browser build.
    /// </summary>
    /// <exception cref="ObjectDisposedException">The session is disposed.</exception>
    /// <exception cref="InvalidOperationException">The engine refused the read.</exception>
    public IReadOnlyList<NetworkEndpoint> BoundEndpoints
    {
        get
        {
            ThrowIfDisposed();
            if (!TryEnterNetworkOperation(out NetworkOperationAdmission admission))
                return [];
            using (admission)
                return IsServer && _backend is NativeNetBackend native ? native.BoundEndpoints() : [];
        }
    }

    /// <summary>
    /// Retrieves the validated join-ticket principal bound to an accepted
    /// client connection. The identity is available before
    /// <see cref="ClientConnected"/> runs and disappears on disconnect.
    /// </summary>
    public bool TryGetAuthenticatedIdentity(ConnectionId client, out JoinTicketIdentity? identity)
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
    // Cached local-client-id reader.
    //
    // `NetworkIdentity.IsOwner` reads `Network.LocalClientId` twice (once
    // for the IsValid guard, once for the comparison) for every replicated
    // entity each tick, so the value is cached rather than read across the
    // managed/native boundary. The pump publishes it and invalidates it from
    // a small set of lifecycle hooks:
    //   * `StartServer` succeeds  -> set to ConnectionId.None (servers have no peer link to themselves)
    //   * `StartClient` is called -> unpublish until the handshake completes
    //   * Connected event         -> publish after the upstream link is visible
    //   * Disconnected event      -> unpublish before removing the upstream link
    //   * Stop / Dispose          -> unpublish before clearing connection state
    // -----------------------------------------------------------------------

    /// <summary>
    /// The cached local client id for this session. See
    /// <see cref="Network.LocalClientId"/> for semantics.
    /// </summary>
    public ConnectionId LocalClientId
    {
        get
        {
            if (!TryEnterNetworkOperation(out NetworkOperationAdmission admission))
                return ConnectionId.None;
            using (admission)
            {
                long snapshot = Interlocked.Read(ref _cachedLocalClientId);
                return new ConnectionId(unchecked((ulong)snapshot));
            }
        }
    }

    /// <summary>
    /// Force the cached local client id to a specific value. Set to
    /// <c>0</c> to mark it unpublished.
    /// </summary>
    private void SetCachedLocalClientId(ulong value)
    {
        Interlocked.Exchange(ref _cachedLocalClientId, unchecked((long)value));
    }

    // -----------------------------------------------------------------------
    // Typed send/broadcast.
    //
    // Each entry point encodes the message with the codec generated for its
    // type, then hands the bytes to the session's backend.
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
                        "SendTarget.AllExceptOwner requires an ownership context and cannot be used from the static "
                            + "message API."
                    );
                case SendTarget.Single:
                    throw new ArgumentException(
                        "SendTarget.Single requires the overload that takes a ConnectionId.",
                        nameof(target)
                    );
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
        where T : struct, INetMessage => Send(in message, target, NetTypeRegistry.GetChannel<T>());

    /// <summary>Send a typed message to a single connection.</summary>
    public void Send<T>(in T message, ConnectionId targetClient, ChannelKind channel)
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
    public void Send<T>(in T message, ConnectionId targetClient)
        where T : struct, INetMessage => Send(in message, targetClient, NetTypeRegistry.GetChannel<T>());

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
        where T : struct, INetMessage => Broadcast(in message, NetTypeRegistry.GetChannel<T>());

    // -----------------------------------------------------------------------
    // Typed subscribe.
    // -----------------------------------------------------------------------

    /// <summary>
    /// Subscribe a handler for messages of type <typeparamref name="T"/>.
    /// The returned token unregisters the handler on Dispose.
    /// </summary>
    public IDisposable OnMessage<T>(Action<ConnectionId, T> handler)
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
        TryActivatePendingReplicationBridge();
        if (_backend is IManagedNetEventSource managedEvents)
        {
            Span<NetLifecycleEvent> small = _managedDrainBuffer;
            int total = 0;
            int written;
            do
            {
                written = managedEvents.DrainEvents(small);
                DispatchManagedEvents(small[..written]);
                total += written;
            } while (written == small.Length && total < 4096);
        }
        ObserveSessionStatus();
        ObserveNetStats();
    }

    internal void DrainInboxes()
    {
        if (!_backendActive && _standaloneHandle == 0)
            return;
        DrainReplicationInbound();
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
        PumpReplicationOutbound();
    }
}
