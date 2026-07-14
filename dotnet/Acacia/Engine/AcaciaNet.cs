// Public managed networking API. Sugar layer over `SessionManager.Default`
// (see NetSession.cs); each call routes through the world-owned session.
//
// Authoritative spec for the C ABI this binds against:
//   crates/acacia-net/FFI_CONTRACT.md
//
// NativeAOT compliance: no reflection, no MakeGenericType, no DynamicMethod.
// Generic methods like `Send<T>` are allowed because the C# source generator
// (sibling W4c agent) emits concrete instantiations at user call sites.

using System.Collections.Generic;
using System.Diagnostics.CodeAnalysis;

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

/// <summary>Explicit transport stack used by a network session.</summary>
public enum NetworkTransportKind : byte
{
    Unspecified = 0,
    Quic = 1,
    WebSocket = 2,
}

/// <summary>Network endpoint with an explicit transport kind.</summary>
public readonly record struct NetworkEndpoint
{
    public NetworkEndpoint(
        NetworkTransportKind transport,
        string host,
        ushort port,
        string path = "",
        bool secure = false)
    {
        if (transport == NetworkTransportKind.Unspecified)
            throw new ArgumentException("Network endpoint transport must be explicit.", nameof(transport));
        if (transport is not NetworkTransportKind.Quic and not NetworkTransportKind.WebSocket)
        {
            throw new ArgumentOutOfRangeException(
                nameof(transport),
                transport,
                "Network endpoint transport must be QUIC or WebSocket.");
        }
        if (string.IsNullOrWhiteSpace(host))
            throw new ArgumentException("Network endpoint host must not be empty.", nameof(host));

        Transport = transport;
        Host = host.Trim();
        Port = port;
        Path = NormalizePath(path);
        Secure = transport == NetworkTransportKind.Quic || secure;
        Address = port == 0 ? Host : FormatHostAndPort(Host, port);
    }

    private NetworkEndpoint(
        NetworkTransportKind transport,
        string host,
        ushort port,
        string path,
        bool secure,
        string address)
    {
        Transport = transport;
        Host = host;
        Port = port;
        Path = NormalizePath(path);
        Secure = transport == NetworkTransportKind.Quic || secure;
        Address = address;
    }

    public NetworkTransportKind Transport { get; }
    public string Host { get; }
    public ushort Port { get; }
    public string Path { get; }
    public bool Secure { get; }
    public string Address { get; }

    public static NetworkEndpoint Quic(string address)
    {
        if (string.IsNullOrWhiteSpace(address))
            throw new ArgumentException("QUIC endpoint address must not be empty.", nameof(address));

        string trimmed = address.Trim();
        if (!Uri.TryCreate("quic://" + trimmed, UriKind.Absolute, out Uri? uri)
            || string.IsNullOrWhiteSpace(uri.Host)
            || uri.Port is < 1 or > ushort.MaxValue
            || (uri.AbsolutePath.Length > 0 && uri.AbsolutePath != "/")
            || uri.Query.Length != 0
            || uri.Fragment.Length != 0
            || uri.UserInfo.Length != 0)
        {
            throw new ArgumentException(
                "QUIC endpoint address must be host:port or [IPv6]:port.",
                nameof(address));
        }
        return new NetworkEndpoint(
            NetworkTransportKind.Quic,
            host: uri.Host,
            port: (ushort)uri.Port,
            path: "",
            secure: false,
            address: FormatHostAndPort(uri.Host, (ushort)uri.Port));
    }

    public static NetworkEndpoint Quic(string host, ushort port) =>
        new(NetworkTransportKind.Quic, host, port);

    public static NetworkEndpoint WebSocket(
        string host,
        ushort port,
        string path = "/",
        bool secure = false) =>
        new(NetworkTransportKind.WebSocket, host, port, path, secure);

    public static NetworkEndpoint WebSocket(Uri uri)
    {
        ArgumentNullException.ThrowIfNull(uri);
        if (uri.Scheme != "ws" && uri.Scheme != "wss")
            throw new ArgumentException("WebSocket endpoint URI must use ws:// or wss://.", nameof(uri));
        int port = uri.IsDefaultPort ? (uri.Scheme == "wss" ? 443 : 80) : uri.Port;
        if (port < 0 || port > ushort.MaxValue)
            throw new ArgumentOutOfRangeException(nameof(uri), "WebSocket endpoint port is outside the ushort range.");
        return WebSocket(uri.Host, (ushort)port, uri.AbsolutePath, uri.Scheme == "wss");
    }

    public Uri ToUri()
    {
        return Transport switch
        {
            NetworkTransportKind.WebSocket => new UriBuilder(Secure ? "wss" : "ws", Host, Port, Path).Uri,
            _ => throw new InvalidOperationException($"Network transport {Transport} does not have a URI form."),
        };
    }

    private static string NormalizePath(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
            return "";
        string trimmed = path.Trim();
        return trimmed.StartsWith("/", StringComparison.Ordinal) ? trimmed : "/" + trimmed;
    }

    internal static string FormatHostAndPort(string host, ushort port)
    {
        string trimmed = host.Trim();
        if (trimmed.StartsWith("[", StringComparison.Ordinal)
            && trimmed.EndsWith("]", StringComparison.Ordinal))
        {
            return $"{trimmed}:{port}";
        }
        return System.Net.IPAddress.TryParse(trimmed, out System.Net.IPAddress? address)
            && address.AddressFamily == System.Net.Sockets.AddressFamily.InterNetworkV6
                ? $"[{trimmed}]:{port}"
                : $"{trimmed}:{port}";
    }

    internal static bool IsLoopbackHost(string host)
    {
        string normalized = host.Trim().TrimStart('[').TrimEnd(']');
        return string.Equals(normalized, "localhost", StringComparison.OrdinalIgnoreCase)
            || System.Net.IPAddress.TryParse(normalized, out System.Net.IPAddress? address)
                && System.Net.IPAddress.IsLoopback(address);
    }
}

internal static class NetworkCredentialPolicyDefaults
{
    internal static NetworkCredentialTransportPolicy ForWebSocket(
        bool secure,
        string host,
        NetworkCredentialTransportPolicy? requested)
    {
        if (requested.HasValue)
            return requested.Value;
        return !secure && NetworkEndpoint.IsLoopbackHost(host)
            ? NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment
            : NetworkCredentialTransportPolicy.RequireEncryption;
    }
}

/// <summary>Explicit client startup options.</summary>
public sealed class NetworkClientOptions
{
    public required NetworkEndpoint Endpoint { get; init; }
    public required NetworkCredentials Credentials { get; init; }
    public QuicClientTrust? QuicTrust { get; init; }
    public NetworkCredentialTransportPolicy CredentialTransportPolicy { get; init; } =
        NetworkCredentialTransportPolicy.RequireEncryption;

    public static NetworkClientOptions Quic(
        NetworkEndpoint endpoint,
        QuicClientTrust trust,
        NetworkCredentials credentials)
    {
        ArgumentNullException.ThrowIfNull(trust);
        ArgumentNullException.ThrowIfNull(credentials);
        if (endpoint.Transport != NetworkTransportKind.Quic)
            throw new ArgumentException("Endpoint must use QUIC.", nameof(endpoint));
        return new NetworkClientOptions
        {
            Endpoint = endpoint,
            QuicTrust = trust,
            Credentials = credentials,
        };
    }

    public static NetworkClientOptions WebSocket(
        NetworkEndpoint endpoint,
        NetworkCredentials credentials,
        NetworkCredentialTransportPolicy? credentialTransportPolicy = null)
    {
        ArgumentNullException.ThrowIfNull(credentials);
        if (endpoint.Transport != NetworkTransportKind.WebSocket)
            throw new ArgumentException("Endpoint must use WebSocket.", nameof(endpoint));
        return new NetworkClientOptions
        {
            Endpoint = endpoint,
            Credentials = credentials,
            CredentialTransportPolicy = NetworkCredentialPolicyDefaults.ForWebSocket(
                endpoint.Secure,
                endpoint.Host,
                credentialTransportPolicy),
        };
    }
}

/// <summary>Explicit server startup options.</summary>
public sealed class NetworkServerOptions
{
    public required NetworkTransportKind Transport { get; init; }
    public string Host { get; init; } = "";
    public ushort Port { get; init; }
    public string Path { get; init; } = "/";
    public bool Secure { get; init; }
    public QuicServerIdentity? QuicIdentity { get; init; }
    public required JoinTicketAuthenticator Authenticator { get; init; }
    public NetworkCredentialTransportPolicy CredentialTransportPolicy { get; init; } =
        NetworkCredentialTransportPolicy.RequireEncryption;

    public static NetworkServerOptions Quic(
        ushort port,
        QuicServerIdentity identity,
        JoinTicketAuthenticator authenticator,
        string host = "[::]") => new()
        {
            Transport = NetworkTransportKind.Quic,
            Host = host,
            Port = port,
            QuicIdentity = identity ?? throw new ArgumentNullException(nameof(identity)),
            Authenticator = authenticator ?? throw new ArgumentNullException(nameof(authenticator)),
        };

    public static NetworkServerOptions WebSocket(
        ushort port,
        JoinTicketAuthenticator authenticator,
        string host = "127.0.0.1",
        string path = "/",
        bool secure = false,
        NetworkCredentialTransportPolicy? credentialTransportPolicy = null)
    {
        ArgumentNullException.ThrowIfNull(authenticator);
        string resolvedHost = string.IsNullOrWhiteSpace(host) ? "127.0.0.1" : host.Trim();
        return new NetworkServerOptions
        {
            Transport = NetworkTransportKind.WebSocket,
            Host = resolvedHost,
            Port = port,
            Path = path,
            Secure = secure,
            Authenticator = authenticator,
            CredentialTransportPolicy = NetworkCredentialPolicyDefaults.ForWebSocket(
                secure,
                resolvedHost,
                credentialTransportPolicy),
        };
    }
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
/// <see cref="NetSession"/> exposed by <see cref="SessionManager.Default"/>.
/// <see cref="NetSession.Create"/> creates independent managed-transport peers;
/// native QUIC state belongs to an engine world, with isolated native peers in
/// the explicit <see cref="NetSession.CreateStandalone()"/> harness.
/// </summary>
public static class Network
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
    public static bool IsServer =>
        SessionManager.TryGetExistingDefault(out NetSession? session) && session.IsServer;

    /// <summary>True while a client is active in the default session.</summary>
    public static bool IsClient =>
        SessionManager.TryGetExistingDefault(out NetSession? session) && session.IsClient;

    /// <summary>True while both server and client roles are active (host mode).</summary>
    public static bool IsHost =>
        SessionManager.TryGetExistingDefault(out NetSession? session) && session.IsHost;

    /// <summary>Snapshot of currently-known connection ids in the default session.</summary>
    public static IReadOnlyCollection<ClientId> Connections =>
        SessionManager.TryGetExistingDefault(out NetSession? session)
            ? session.Connections
            : Array.Empty<ClientId>();

    /// <summary>Retrieves the validated join-ticket principal for an accepted client.</summary>
    public static bool TryGetAuthenticatedIdentity(
        ClientId client,
        out JoinTicketIdentity? identity) =>
        TryGetAuthenticatedIdentityFromExistingSession(client, out identity);

    private static bool TryGetAuthenticatedIdentityFromExistingSession(
        ClientId client,
        out JoinTicketIdentity? identity)
    {
        if (SessionManager.TryGetExistingDefault(out NetSession? session))
            return session.TryGetAuthenticatedIdentity(client, out identity);
        identity = null;
        return false;
    }

    /// <summary>Detail carried by the most recently observed transport error.</summary>
    public static string LastErrorDetail =>
        SessionManager.TryGetExistingDefault(out NetSession? session)
            ? session.LastErrorDetail
            : string.Empty;

    /// <summary>Whether <see cref="LastErrorDetail"/> was truncated by the native ABI.</summary>
    public static bool LastErrorDetailTruncated =>
        SessionManager.TryGetExistingDefault(out NetSession? session)
        && session.LastErrorDetailTruncated;

    /// <summary>Lifecycle events dropped from the engine-facing bounded queue.</summary>
    public static ulong EngineEventsDropped =>
        SessionManager.TryGetExistingDefault(out NetSession? session)
            ? session.EngineEventsDropped
            : 0;

    /// <summary>Lifecycle events dropped from the managed-facing bounded queue.</summary>
    public static ulong ManagedEventsDropped =>
        SessionManager.TryGetExistingDefault(out NetSession? session)
            ? session.ManagedEventsDropped
            : 0;

    /// <summary>Raised once per accepted remote peer.</summary>
    public static event Action<ClientId> ClientConnected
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
    public static event Action<ClientId, DisconnectReason> ClientDisconnected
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
    public static event Action<ClientId, NetError> ConnectionError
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
    public static ClientId LocalClientId =>
        SessionManager.TryGetExistingDefault(out NetSession? session)
            ? session.LocalClientId
            : ClientId.None;

    /// <summary>Send generated raw payload bytes to a single connection.</summary>
    public static uint SendRaw(ClientId targetClient, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload) =>
        SessionManager.Default.SendRaw(targetClient, typeId, channel, payload);

    /// <summary>Broadcast generated raw payload bytes to every connected peer.</summary>
    public static uint BroadcastRaw(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload) =>
        SessionManager.Default.BroadcastRaw(typeId, channel, payload);

    /// <summary>Send generated RPC payload bytes through the active session.</summary>
    public static uint SendRpcRaw(ulong typeId, byte targetKind, ulong targetConn, ReadOnlySpan<byte> payload) =>
        SessionManager.Default.SendRpcRaw(typeId, targetKind, targetConn, payload);
}

// ---------------------------------------------------------------------------
// World-owned default session. `Network.*` is sugar over `Default`.
// ---------------------------------------------------------------------------

internal static class SessionManager
{
    private static NetSession? _default;
    private static readonly object _lock = new();
    private static readonly List<NetSession> FailedAdministrativeSessions = new();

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

    internal static bool TryGetExistingDefault([NotNullWhen(true)] out NetSession? session)
    {
        lock (_lock)
        {
            session = _default;
            return session is not null;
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

    internal static bool ResetForPlayExit()
    {
        NetSession[] retained;
        lock (_lock)
        {
            _default = null;
            retained = FailedAdministrativeSessions.ToArray();
            FailedAdministrativeSessions.Clear();
        }

        bool succeeded = true;
        foreach (NetSession session in retained
            .Concat(NetPump.TakeAllForPlayExit())
            .Distinct())
        {
            if (!session.AbandonForPlayExit())
            {
                succeeded = false;
                lock (_lock)
                    FailedAdministrativeSessions.Add(session);
            }
        }
        return succeeded;
    }

    internal static bool QuiesceManagedBackendsForPlayExit()
    {
        NetSession[] sessions;
        lock (_lock)
        {
            IEnumerable<NetSession> tracked = FailedAdministrativeSessions
                .Concat(NetPump.SnapshotForPlayExit());
            if (_default is not null)
                tracked = tracked.Append(_default);
            sessions = tracked.Distinct().ToArray();
        }
        bool succeeded = true;
        foreach (NetSession session in sessions)
        {
            try
            {
                succeeded &= session.QuiesceManagedBackendForPlayExit();
            }
            catch
            {
                succeeded = false;
            }
        }
        return succeeded;
    }

    internal static bool CanBeginPlayGeneration
    {
        get
        {
            lock (_lock)
            {
                return _default is null
                    && FailedAdministrativeSessions.Count == 0
                    && NetPump.IsEmpty;
            }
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
