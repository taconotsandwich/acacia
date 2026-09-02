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

/// <summary>
/// Immutable snapshot of the native network runtime counters. Counters are
/// monotonic until the world-owned network session is rebuilt.
/// </summary>
public readonly record struct NetStats(
    ulong ConnectCommands,
    ulong CancelConnectCommands,
    ulong DisconnectCommands,
    ulong SendCommands,
    ulong BroadcastCommands,
    ulong CommandBackpressure,
    ulong CommandByteBackpressure,
    ulong CommandDisconnected,
    ulong TransportErrors,
    ulong ConnectionsOpened,
    ulong ConnectionsClosed,
    ulong FramesSent,
    ulong BytesSent,
    ulong TransportPayloadsReceived,
    ulong BytesReceived,
    ulong FramesReceived,
    ulong FrameDecodeErrors,
    ulong PartialFrames,
    ulong UnknownMessageIds,
    ulong RawMessagesRouted,
    ulong RawInboxMessagesDropped,
    ulong RawInboxBytesDropped,
    ulong TypedMessagesRouted,
    ulong TypedInboxMessagesDropped,
    ulong TypedInboxBytesDropped,
    ulong TypedDecodeErrors,
    ulong TapMessagesDropped,
    ulong TapBytesDropped);

public sealed partial class NetSession {

    private NetStats _stats;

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

    /// <summary>Latest engine-pump snapshot of the native runtime counters.</summary>
    public NetStats Stats
    {
        get
        {
            lock (_stateLock) return _stats;
        }
    }

    private void ObserveNetStats()
    {
        if (_backend.Kind != NetworkTransportKind.Quic)
        {
            lock (_stateLock) _stats = default;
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
                stats.ConnectCommands,
                stats.CancelConnectCommands,
                stats.DisconnectCommands,
                stats.SendCommands,
                stats.BroadcastCommands,
                stats.CommandBackpressure,
                stats.CommandByteBackpressure,
                stats.CommandDisconnected,
                stats.TransportErrors,
                stats.ConnectionsOpened,
                stats.ConnectionsClosed,
                stats.FramesSent,
                stats.BytesSent,
                stats.TransportPayloadsReceived,
                stats.BytesReceived,
                stats.FramesReceived,
                stats.FrameDecodeErrors,
                stats.PartialFrames,
                stats.UnknownMessageIds,
                stats.RawMessagesRouted,
                stats.RawInboxMessagesDropped,
                stats.RawInboxBytesDropped,
                stats.TypedMessagesRouted,
                stats.TypedInboxMessagesDropped,
                stats.TypedInboxBytesDropped,
                stats.TypedDecodeErrors,
                stats.TapMessagesDropped,
                stats.TapBytesDropped);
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
    // these three entry points after encoding the payload into postcard-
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
        ObserveNetStats();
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
}
