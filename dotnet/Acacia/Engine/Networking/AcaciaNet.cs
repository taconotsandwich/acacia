// Public managed networking API. Sugar layer over `SessionManager.Default`
// (see NetSession.cs); each call routes through the world-owned session.
//
// Authoritative spec for the C ABI this binds against:
//   crates/acacia-net/src/ffi.rs
//
// NativeAOT compliance: no reflection, no MakeGenericType, no DynamicMethod.
// Generic methods like `Send<T>` are allowed because the C# source generator
// (sibling W4c agent) emits concrete instantiations at user call sites.

using System.Collections.Generic;
using System.Diagnostics.CodeAnalysis;

namespace Acacia.Engine.Networking;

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
/// see <c>crates/acacia-net/src/ffi.rs</c>.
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
