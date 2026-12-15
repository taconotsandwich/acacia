// Public managed networking API. Sugar layer over `SessionManager.Default`
// (see NetSession.cs); each call routes through the world-owned session.
//
// Authoritative spec for the C ABI this binds against:
//   crates/acacia-net/src/ffi.rs
//
// NativeAOT compliance: no reflection, no MakeGenericType, no DynamicMethod.
// Generic methods like `Send<T>` are allowed because the C# source generator
// (sibling W4c agent) emits concrete instantiations at user call sites.


namespace Acacia.Engine.Networking;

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
