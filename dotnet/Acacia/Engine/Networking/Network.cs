// Public managed networking API. Sugar layer over `SessionManager.Default`
// (see NetSession.cs); each call routes through the world-owned session.
//
// Authoritative spec for the C ABI this binds against:
//   crates/acacia-net-ffi/src/lib.rs
//
// NativeAOT compliance: no reflection, no MakeGenericType, no DynamicMethod.
// Generic methods like `Send<T>` are allowed because the C# source generator
// (sibling W4c agent) emits concrete instantiations at user call sites.

namespace Acacia.Engine.Networking;

/// <summary>
/// User-facing networking API. Lifecycle (<c>StartServer</c>, <c>StartClient</c>,
/// <c>StartHost</c>, <c>Stop</c>) plus typed message <c>Send</c> /
/// <c>OnMessage</c> hooks. All operations route through the implicit
/// <see cref="NetSession"/> exposed by <see cref="SessionManager.Default"/>.
/// <see cref="NetSession.Create"/> creates independent managed-transport peers;
/// native QUIC state belongs to an engine world, with isolated native peers in
/// the explicit <see cref="NetSession.CreateStandalone()"/> harness.
/// </summary>
public static partial class Network
{
    /// <summary>Start a listening server using an explicit transport.</summary>
    public static void StartServer(NetworkServerOptions options) => SessionManager.Default.StartServer(options);

    /// <summary>Connect to a server using an explicit transport endpoint.</summary>
    public static void StartClient(NetworkClientOptions options) => SessionManager.Default.StartClient(options);

    /// <summary>Start as host using an explicit server transport.</summary>
    public static void StartHost(NetworkServerOptions options) => SessionManager.Default.StartHost(options);

    /// <summary>Stop the active session, disconnecting all peers.</summary>
    public static void Stop()
    {
        if (SessionManager.TryGetExistingDefault(out NetSession? session))
            session.Stop();
    }

    /// <summary>True while a listening server is active in the default session.</summary>
    public static bool IsServer => SessionManager.TryGetExistingDefault(out NetSession? session) && session.IsServer;

    /// <summary>True while a client is active in the default session.</summary>
    public static bool IsClient => SessionManager.TryGetExistingDefault(out NetSession? session) && session.IsClient;

    /// <summary>True while both server and client roles are active (host mode).</summary>
    public static bool IsHost => SessionManager.TryGetExistingDefault(out NetSession? session) && session.IsHost;

    /// <summary>Snapshot of currently-known connection ids in the default session.</summary>
    public static IReadOnlyCollection<ConnectionId> Connections =>
        SessionManager.TryGetExistingDefault(out NetSession? session)
            ? session.Connections
            : Array.Empty<ConnectionId>();

    /// <summary>
    /// What the default session listens on, in listener order, each endpoint with the port the system gave it. Empty
    /// while no server or host runs, and in a browser build.
    /// </summary>
    /// <exception cref="InvalidOperationException">The engine refused the read.</exception>
    public static IReadOnlyList<NetworkEndpoint> BoundEndpoints =>
        SessionManager.TryGetExistingDefault(out NetSession? session) ? session.BoundEndpoints : [];

    /// <summary>Retrieves the validated join-ticket principal for an accepted client.</summary>
    public static bool TryGetAuthenticatedIdentity(ConnectionId client, out JoinTicketIdentity? identity) =>
        TryGetAuthenticatedIdentityFromExistingSession(client, out identity);

    private static bool TryGetAuthenticatedIdentityFromExistingSession(
        ConnectionId client,
        out JoinTicketIdentity? identity
    )
    {
        if (SessionManager.TryGetExistingDefault(out NetSession? session))
            return session.TryGetAuthenticatedIdentity(client, out identity);
        identity = null;
        return false;
    }

    /// <summary>Detail carried by the most recently observed transport error.</summary>
    public static string LastErrorDetail =>
        SessionManager.TryGetExistingDefault(out NetSession? session) ? session.LastErrorDetail : string.Empty;

    /// <summary>Whether <see cref="LastErrorDetail"/> was truncated by the native ABI.</summary>
    public static bool LastErrorDetailTruncated =>
        SessionManager.TryGetExistingDefault(out NetSession? session) && session.LastErrorDetailTruncated;

    /// <summary>Lifecycle events dropped from the engine-facing bounded queue.</summary>
    public static ulong EngineEventsDropped =>
        SessionManager.TryGetExistingDefault(out NetSession? session) ? session.EngineEventsDropped : 0;

    /// <summary>Lifecycle events dropped from the managed-facing bounded queue.</summary>
    public static ulong ManagedEventsDropped =>
        SessionManager.TryGetExistingDefault(out NetSession? session) ? session.ManagedEventsDropped : 0;

    /// <summary>Latest engine-pump snapshot of the native runtime counters.</summary>
    public static NetStats Stats =>
        SessionManager.TryGetExistingDefault(out NetSession? session) ? session.Stats : default;

    /// <summary>Raised once per accepted remote peer.</summary>
    public static event Action<ConnectionId> ClientConnected
    {
        add
        {
            using IDisposable admission = ManagedServiceStartGate.Enter();
            SessionManager.Default.ClientConnected += value;
        }
        remove
        {
            if (SessionManager.TryGetExistingDefault(out NetSession? session))
                session.ClientConnected -= value;
        }
    }

    /// <summary>Raised once per peer-loss (graceful or otherwise).</summary>
    public static event Action<ConnectionId, DisconnectReason> ClientDisconnected
    {
        add
        {
            using IDisposable admission = ManagedServiceStartGate.Enter();
            SessionManager.Default.ClientDisconnected += value;
        }
        remove
        {
            if (SessionManager.TryGetExistingDefault(out NetSession? session))
                session.ClientDisconnected -= value;
        }
    }

    /// <summary>Raised whenever the transport surface reports an error.</summary>
    public static event Action<ConnectionId, NetError> ConnectionError
    {
        add
        {
            using IDisposable admission = ManagedServiceStartGate.Enter();
            SessionManager.Default.ConnectionError += value;
        }
        remove
        {
            if (SessionManager.TryGetExistingDefault(out NetSession? session))
                session.ConnectionError -= value;
        }
    }

    /// <summary>Send a typed message to a target group.</summary>
    public static void Send<T>(in T message, SendTarget target, ChannelKind channel)
        where T : struct, INetMessage => SessionManager.Default.Send(in message, target, channel);

    /// <summary>Send a typed message to a target group using the message type's default channel.</summary>
    public static void Send<T>(in T message, SendTarget target)
        where T : struct, INetMessage => SessionManager.Default.Send(in message, target);

    /// <summary>Send a typed message to a single connection.</summary>
    public static void Send<T>(in T message, ConnectionId targetClient, ChannelKind channel)
        where T : struct, INetMessage => SessionManager.Default.Send(in message, targetClient, channel);

    /// <summary>Send a typed message to a single connection using the message type's default channel.</summary>
    public static void Send<T>(in T message, ConnectionId targetClient)
        where T : struct, INetMessage => SessionManager.Default.Send(in message, targetClient);

    /// <summary>Broadcast a typed message to every connected peer.</summary>
    public static void Broadcast<T>(in T message, ChannelKind channel)
        where T : struct, INetMessage => SessionManager.Default.Broadcast(in message, channel);

    /// <summary>Broadcast a typed message using the message type's default channel.</summary>
    public static void Broadcast<T>(in T message)
        where T : struct, INetMessage => SessionManager.Default.Broadcast(in message);

    /// <summary>
    /// Subscribe a handler for messages of type <typeparamref name="T"/>.
    /// Returns an <see cref="IDisposable"/> that unregisters the handler.
    /// </summary>
    public static IDisposable OnMessage<T>(Action<ConnectionId, T> handler)
        where T : struct, INetMessage => SessionManager.Default.OnMessage(handler);

    /// <summary>
    /// W8.5 fix A8: the connection id the local app's "own client" appears
    /// under to the runtime. Returns <see cref="ConnectionId.None"/> on the
    /// server (the server does not have a peer link to itself) or before
    /// the first connection completes.
    /// </summary>
    /// <remarks>
    /// <para>Pre-W8.5 the C# side could not answer "is this entity owned by the
    /// local client?" on clients because the local id was not surfaced
    /// through the FFI. <see cref="NetworkIdentity.IsOwner"/> now consults
    /// this value via a cached read.</para>
    /// <para>W10 fix #10: this property is cached on the active
    /// <see cref="NetSession"/> and invalidated on Connected/Disconnected
    /// events and across Start/Stop boundaries, so a hot
    /// <see cref="NetworkIdentity.IsOwner"/> check no longer crosses the
    /// FFI on every replicated entity per tick.</para>
    /// </remarks>
    public static ConnectionId LocalClientId =>
        SessionManager.TryGetExistingDefault(out NetSession? session) ? session.LocalClientId : ConnectionId.None;

    /// <summary>Send generated raw payload bytes to a single connection.</summary>
    public static uint SendRaw(
        ConnectionId targetClient,
        ulong typeId,
        ChannelKind channel,
        ReadOnlySpan<byte> payload
    ) => SessionManager.Default.SendRaw(targetClient, typeId, channel, payload);

    /// <summary>Broadcast generated raw payload bytes to every connected peer.</summary>
    public static uint BroadcastRaw(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload) =>
        SessionManager.Default.BroadcastRaw(typeId, channel, payload);

    /// <summary>Send generated RPC payload bytes through the active session.</summary>
    public static uint SendRpcRaw(ulong typeId, byte targetKind, ulong targetConn, ReadOnlySpan<byte> payload) =>
        SessionManager.Default.SendRpcRaw(typeId, targetKind, targetConn, payload);

    /// <summary>True after the peer's initial replicated state and script attachments are hydrated.</summary>
    public static bool IsPeerReady(ConnectionId peer) => NativeMethods.acacia_net_peer_ready(peer.Raw) != 0;

    public static unsafe bool TryFind(ulong networkId, out Node? node)
    {
        Entity entity = default;
        NetStatus.ThrowIfError(
            NativeMethods.acacia_net_entity_find(networkId, (IntPtr)(&entity)),
            "acacia_net_entity_find"
        );
        node = Node.TryFromEntity(entity);
        return node is not null;
    }

    public static bool TryGetIdentity(Node node, out NetworkIdentity identity)
    {
        ArgumentNullException.ThrowIfNull(node);
        identity = IdentityOf(node.Inner);
        return identity.IsValid;
    }

    /// <summary>
    /// The network id a sent <see cref="Entity"/> carries: 0 for no entity or a
    /// dead one. A live entity must be replicated, or the peer could not resolve it.
    /// </summary>
    internal static ulong NetworkIdOf(Entity entity)
    {
        if (!entity.IsAlive)
            return 0;
        ulong networkId = IdentityOf(entity).NetworkId;
        if (networkId == 0)
            throw new InvalidOperationException(
                $"{entity} has no network identity; only replicated entities can be sent."
            );
        return networkId;
    }

    /// <summary>
    /// The local entity with a received network id, or the default reference when this peer has none.
    /// </summary>
    internal static unsafe Entity EntityOf(ulong networkId)
    {
        Entity entity = default;
        NetStatus.ThrowIfError(
            NativeMethods.acacia_net_entity_find(networkId, (IntPtr)(&entity)),
            "acacia_net_entity_find"
        );
        return entity;
    }

    private static unsafe NetworkIdentity IdentityOf(Entity entity)
    {
        FfiNetworkIdentity snapshot = default;
        NetStatus.ThrowIfError(
            NativeMethods.acacia_net_entity_identity(entity, (IntPtr)(&snapshot)),
            "acacia_net_entity_identity"
        );
        return new NetworkIdentity(snapshot.NetworkId, new ConnectionId(snapshot.Owner));
    }

    /// <summary>Transfer ownership on the authority; ConnectionId.None returns ownership to the server.</summary>
    public static void SetOwner(Node node, ConnectionId owner)
    {
        ArgumentNullException.ThrowIfNull(node);
        NetStatus.ThrowIfError(
            NativeMethods.acacia_net_entity_set_owner(node.Inner, owner.Raw),
            "acacia_net_entity_set_owner"
        );
    }

    /// <summary>
    /// Disconnect one connected client on the authority. Inside a script callback the disconnect
    /// applies when the callback commits; a client that is not connected is ignored.
    /// <see cref="ClientDisconnected"/> follows.
    /// </summary>
    public static void Disconnect(ConnectionId peer)
    {
        if (!peer.IsValid)
            throw new ArgumentException("ConnectionId.None does not identify a client.", nameof(peer));
        NetStatus.ThrowIfError(NativeMethods.acacia_net_peer_disconnect(peer.Raw), "acacia_net_peer_disconnect");
    }

    /// <summary>
    /// Acknowledge the current owner-only server RPC after its callback commits.
    /// Its InputTick, the client's fixed step number when it sent the call, must advance
    /// for this script attachment, so a client sends at most one input per fixed step.
    /// Throws a <see cref="NetException"/> with <see cref="NetError.Conflict"/> when the
    /// tick does not advance.
    /// </summary>
    public static void AcknowledgeInput() =>
        NetStatus.ThrowIfError(NativeMethods.acacia_net_acknowledge_input(), "Acknowledge input");

    /// <summary>Read the input confirmed by this script's latest applied authoritative state.</summary>
    public static unsafe bool TryGetInputAck(AcaciaScript script, out NetworkInputAck acknowledgment)
    {
        ArgumentNullException.ThrowIfNull(script);
        FfiNetworkInputAck value = default;
        NetStatus.ThrowIfError(
            NativeMethods.acacia_net_input_ack(
                script.Entity,
                script.ScriptTypeId,
                script.AttachmentIdentity,
                (IntPtr)(&value)
            ),
            "Read input acknowledgment"
        );
        acknowledgment = new NetworkInputAck(value.SnapshotSequence, checked((uint)value.Sequence), value.ServerTick);
        return value.Valid != 0;
    }

    /// <summary>
    /// Send a script RPC. The engine stamps it with the number of the current fixed step
    /// (the last step outside one) as its <see cref="RpcContext.InputTick"/>.
    /// </summary>
    public static unsafe void SendScriptRpc(
        AcaciaScript script,
        ulong method,
        RpcTarget? target,
        ConnectionId recipient,
        ReadOnlySpan<byte> payload
    )
    {
        ArgumentNullException.ThrowIfNull(script);
        if (payload.Length > 65536)
            throw new ArgumentOutOfRangeException(nameof(payload));
        if (script.Entity.Bits == 0 || script.AttachmentIdentity == 0)
            throw new InvalidOperationException("RPC requires a live script attachment.");
        if (
            target is < RpcTarget.All or > RpcTarget.Observers
            || (target != RpcTarget.Single && recipient != ConnectionId.None)
        )
            throw new ArgumentException("RPC recipient is only valid for a single-peer target.");
        FfiScriptRpcRequest request = new()
        {
            Entity = script.Entity.Bits,
            ScriptType = script.ScriptTypeId,
            Attachment = script.AttachmentIdentity,
            Method = method,
            Recipient = recipient.Raw,
            Target = target.HasValue ? (uint)target.Value : 255,
        };
        fixed (byte* bytes = payload)
        {
            NetStatus.ThrowIfError(
                NativeMethods.acacia_net_script_rpc_send((IntPtr)(&request), (IntPtr)bytes, payload.Length),
                "Send script RPC"
            );
        }
    }

    /// <summary>Read a ready server peer's fresh clock sample. Authorities may use ConnectionId.None.</summary>
    public static bool TryGetTime(ConnectionId peer, out NetworkTime time)
    {
        unsafe
        {
            FfiNetworkTime snapshot = default;
            NetStatus.ThrowIfError(NativeMethods.acacia_net_time(peer.Raw, (IntPtr)(&snapshot)), "acacia_net_time");
            time = new NetworkTime(
                snapshot.ServerTick,
                snapshot.ServerElapsed,
                snapshot.FixedDeltaTime,
                snapshot.RoundTripTime,
                snapshot.SampleAge
            );
            return snapshot.Valid != 0;
        }
    }
}
