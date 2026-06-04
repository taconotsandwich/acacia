// Public managed networking API. Sugar layer over `SessionManager.Default`
// (see NetSession.cs); each call routes through the corresponding
// `NetSession` instance method to keep the multi-session escape hatch in
// scope.
//
// Authoritative spec for the C ABI this binds against:
//   crates/acacia-net/FFI_CONTRACT.md
//
// NativeAOT compliance: no reflection, no MakeGenericType, no DynamicMethod.
// Generic methods like `Send<T>` are allowed because the C# source generator
// (sibling W4c agent) emits concrete instantiations at user call sites.

using System.Collections.Generic;

namespace Acacia.Engine;

// ---------------------------------------------------------------------------
// Public enums and identity types.
// ---------------------------------------------------------------------------

/// <summary>Wire channel kind. Discriminants match the Rust ABI exactly.</summary>
public enum ChannelKind : byte
{
    ReliableOrdered = 0,
    ReliableUnordered = 1,
    Unreliable = 2,
}

/// <summary>Send-target descriptor for typed broadcasts.</summary>
public enum SendTarget : byte
{
    Server = 0,
    All = 1,
    AllExceptOwner = 2,
    Single = 3,
}

/// <summary>
/// Why a peer was disconnected. Mirrors Rust's <c>FfiDisconnectReason</c>;
/// see <c>crates/acacia-net/FFI_CONTRACT.md</c>.
/// </summary>
public enum DisconnectReason : byte
{
    ClosedByPeer = 0,
    Lost = 1,
    AuthRejected = 2,
    Error = 3,
}

/// <summary>
/// Net-side error code, mirroring <c>NetError</c> in
/// <c>crates/acacia-net/src/core/error.rs</c>. The FFI surface returns these
/// as <c>u32</c> status codes (see <c>net_status</c> in ffi.rs).
/// </summary>
public enum NetError : uint
{
    None = 0,
    Io = 100,
    Codec = 101,
    Backpressure = 102,
    NotConnected = 103,
    Conflict = 104,
    Transport = 105,
    AuthRejected = 106,
    FrameTooLarge = 107,
    NetMissing = 110,
    WorldUnavailable = 111,
}

/// <summary>
/// Opaque identifier for a network connection. The underlying value is an
/// engine-side <c>ConnectionId</c>; treat it as a token, not a pointer.
/// </summary>
public readonly struct ClientId : IEquatable<ClientId>
{
    public readonly ulong Raw;

    public ClientId(ulong raw)
    {
        Raw = raw;
    }

    /// <summary>Sentinel "no connection". Equal to <c>default(ClientId)</c>.</summary>
    public static ClientId None => new(0);

    public bool IsValid => Raw != 0;

    public bool Equals(ClientId other) => Raw == other.Raw;
    public override bool Equals(object? obj) => obj is ClientId other && Equals(other);
    public override int GetHashCode() => Raw.GetHashCode();
    public override string ToString() => $"ClientId({Raw})";

    public static bool operator ==(ClientId left, ClientId right) => left.Equals(right);
    public static bool operator !=(ClientId left, ClientId right) => !left.Equals(right);
}

/// <summary>
/// Marker interface implemented by every <c>[NetMessage]</c>-attributed
/// struct. The source generator validates this marker and emits the concrete
/// <c>Encode</c>/<c>Decode</c> calls that <c>Network.Send&lt;T&gt;</c> /
/// <c>Network.OnMessage&lt;T&gt;</c> route through.
/// </summary>
public interface INetMessage
{
}

// ---------------------------------------------------------------------------
// Public static facade. Sugar over SessionManager.Default.
// ---------------------------------------------------------------------------

/// <summary>
/// User-facing networking API. Lifecycle (<c>StartServer</c>, <c>StartClient</c>,
/// <c>StartHost</c>, <c>Stop</c>) plus typed message <c>Send</c> /
/// <c>OnMessage</c> hooks. All operations route through the implicit
/// <see cref="NetSession"/> exposed by <see cref="SessionManager.Default"/>;
/// games that need multiple peers in-process construct their own
/// <see cref="NetSession"/> via <see cref="NetSession.Create"/>.
/// </summary>
public static class Network
{
    /// <summary>Start a listening server on the given port.</summary>
    public static void StartServer(ushort port) => SessionManager.Default.StartServer(port);

    /// <summary>Connect to a server at the given address ("host:port" or "[::1]:port").</summary>
    public static void StartClient(string address) => SessionManager.Default.StartClient(address);

    /// <summary>Start as host (server + local client). Convenience for single-process play.</summary>
    public static void StartHost(ushort port = 7777) => SessionManager.Default.StartHost(port);

    /// <summary>Stop the active session, disconnecting all peers.</summary>
    public static void Stop() => SessionManager.Default.Stop();

    /// <summary>True while a listening server is active in the default session.</summary>
    public static bool IsServer => SessionManager.Default.IsServer;

    /// <summary>True while a client is active in the default session.</summary>
    public static bool IsClient => SessionManager.Default.IsClient;

    /// <summary>True while both server and client roles are active (host mode).</summary>
    public static bool IsHost => SessionManager.Default.IsHost;

    /// <summary>Snapshot of currently-known connection ids in the default session.</summary>
    public static IReadOnlyCollection<ClientId> Connections => SessionManager.Default.Connections;

    /// <summary>Raised once per accepted remote peer.</summary>
    public static event Action<ClientId> ClientConnected
    {
        add => SessionManager.Default.ClientConnected += value;
        remove => SessionManager.Default.ClientConnected -= value;
    }

    /// <summary>Raised once per peer-loss (graceful or otherwise).</summary>
    public static event Action<ClientId, DisconnectReason> ClientDisconnected
    {
        add => SessionManager.Default.ClientDisconnected += value;
        remove => SessionManager.Default.ClientDisconnected -= value;
    }

    /// <summary>Raised whenever the transport surface reports an error.</summary>
    public static event Action<ClientId, NetError> ConnectionError
    {
        add => SessionManager.Default.ConnectionError += value;
        remove => SessionManager.Default.ConnectionError -= value;
    }

    /// <summary>Send a typed message to a target group.</summary>
    public static void Send<T>(in T message, SendTarget target, ChannelKind channel)
        where T : struct, INetMessage
        => SessionManager.Default.Send(in message, target, channel);

    /// <summary>Send a typed message to a target group using the message type's default channel.</summary>
    public static void Send<T>(in T message, SendTarget target)
        where T : struct, INetMessage
        => SessionManager.Default.Send(in message, target);

    /// <summary>Send a typed message to a single connection.</summary>
    public static void Send<T>(in T message, ClientId targetClient, ChannelKind channel)
        where T : struct, INetMessage
        => SessionManager.Default.Send(in message, targetClient, channel);

    /// <summary>Send a typed message to a single connection using the message type's default channel.</summary>
    public static void Send<T>(in T message, ClientId targetClient)
        where T : struct, INetMessage
        => SessionManager.Default.Send(in message, targetClient);

    /// <summary>Broadcast a typed message to every connected peer.</summary>
    public static void Broadcast<T>(in T message, ChannelKind channel)
        where T : struct, INetMessage
        => SessionManager.Default.Broadcast(in message, channel);

    /// <summary>Broadcast a typed message using the message type's default channel.</summary>
    public static void Broadcast<T>(in T message)
        where T : struct, INetMessage
        => SessionManager.Default.Broadcast(in message);

    /// <summary>
    /// Subscribe a handler for messages of type <typeparamref name="T"/>.
    /// Returns an <see cref="IDisposable"/> that unregisters the handler.
    /// </summary>
    public static IDisposable OnMessage<T>(Action<ClientId, T> handler)
        where T : struct, INetMessage
        => SessionManager.Default.OnMessage(handler);

    /// <summary>
    /// W8.5 fix A8: the connection id the local app's "own client" appears
    /// under to the runtime. Returns <see cref="ClientId.None"/> on the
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
    public static ClientId LocalClientId => SessionManager.Default.LocalClientId;
}

// ---------------------------------------------------------------------------
// Multi-session escape hatch. `Network.*` is sugar over `Default`.
// ---------------------------------------------------------------------------

internal static class SessionManager
{
    private static NetSession? _default;
    private static readonly object _lock = new();

    public static NetSession Default
    {
        get
        {
            if (_default != null) return _default;
            lock (_lock)
            {
                _default ??= NetSession.CreateDefault();
            }
            return _default;
        }
    }

    /// <summary>For tests / teardown: replace the default session.</summary>
    internal static void ResetDefault(NetSession? replacement = null)
    {
        lock (_lock)
        {
            var existing = _default;
            existing?.Dispose();
            _default = replacement;
        }
    }
}

// ---------------------------------------------------------------------------
// NetworkIdentity. Managed-only Component bridge — there is no Rust-side
// `NetworkIdentity` ECS component yet (that lands in W5+). For now this
// records the bookkeeping the source generator and game code need.
// ---------------------------------------------------------------------------

/// <summary>
/// Marks a node as network-replicated and carries its replication identity
/// and ownership metadata. The full server/client/owner discrimination is
/// driven by <see cref="Network"/> state at query time; the Rust-side
/// authority component lands in W5.
/// </summary>
public sealed class NetworkIdentity : Component
{
    /// <summary>Stable id for this entity inside the replication registry.</summary>
    public uint NetworkId { get; internal set; }

    /// <summary>Which connection owns this entity. <see cref="ClientId.None"/> means "server-only".</summary>
    public ClientId Owner { get; internal set; }

    /// <summary>True when the local app is acting as the server (host included).</summary>
    public bool IsServer => Network.IsServer;

    /// <summary>True when the local app is acting as a client (host included).</summary>
    public bool IsClient => Network.IsClient;

    /// <summary>True when the local app owns this entity.</summary>
    /// <remarks>
    /// W8.5 fix A8: on a client this now consults
    /// <see cref="Network.LocalClientId"/> (sourced from
    /// `acacia_net_local_client_id`). On the server, an entity with no
    /// owner is owned by the server itself; an entity with a client owner
    /// returns true only when the local app is acting as that owner
    /// (which on the server is never, since clients are remote peers).
    /// W10 fix #10: reads <see cref="Network.LocalClientId"/> exactly once
    /// per call (previously twice -- one for the IsValid guard and one for
    /// the comparison). Combined with the session-side cache the hot path
    /// is now zero FFI calls per replicated entity per tick.
    /// </remarks>
    public bool IsOwner
    {
        get
        {
            // Server: an entity with no owner field is server-owned.
            if (Network.IsServer && !Owner.IsValid) return true;
            // Client: compare owner against the FFI-reported local id,
            // read once. The FFI returns 0 (ClientId.None) on the server,
            // so this path only fires meaningfully on clients.
            ClientId local = Network.LocalClientId;
            return local.IsValid && Owner == local;
        }
    }
}
