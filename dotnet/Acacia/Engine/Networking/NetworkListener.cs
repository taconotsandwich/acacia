namespace Acacia.Engine.Networking;

/// <summary>One address a server listens on, with the settings of its transport.</summary>
public sealed class NetworkListener
{
    public NetworkTransportKind Transport { get; }
    public string Host { get; }

    /// <summary>
    /// The port to bind. Port 0 takes a free port, which <see cref="NetSession.BoundEndpoints"/> names once the server
    /// runs.
    /// </summary>
    public ushort Port { get; }
    public string Path { get; }
    public NetworkServerIdentity? Identity { get; }
    public WebSocketServerSecurity? WebSocketSecurity { get; }
    public IReadOnlyList<string> AllowedOrigins { get; }

    private NetworkListener(
        NetworkTransportKind transport,
        string host,
        ushort port,
        string path,
        NetworkServerIdentity? identity,
        WebSocketServerSecurity? security,
        IReadOnlyList<string>? allowedOrigins
    )
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(host);
        host = host.Trim();
        string address = host.StartsWith('[') && host.EndsWith(']') && host.Contains(':') ? host[1..^1] : host;
        if (!NetworkEndpoint.TryReadAddress(address, out _))
            throw new ArgumentException(
                "A listener host is an IP address, such as `127.0.0.1` or `[::]`.",
                nameof(host)
            );
        ArgumentNullException.ThrowIfNull(path);
        Transport = transport;
        Host = host;
        Port = port;
        Path = path;
        Identity = identity;
        WebSocketSecurity = security;
        AllowedOrigins = Array.AsReadOnly(allowedOrigins?.ToArray() ?? Array.Empty<string>());
    }

    /// <summary>
    /// A QUIC listener on the IP address <paramref name="host"/>, which presents <paramref name="identity"/>. Port 0
    /// takes a free port.
    /// </summary>
    public static NetworkListener Quic(string host, ushort port, NetworkServerIdentity identity) =>
        QuicWithOptionalIdentity(host, port, identity ?? throw new ArgumentNullException(nameof(identity)));

    /// <summary>
    /// A QUIC listener that <see cref="NetworkServerOptions.WithQuicIdentity"/> has to complete before a start when
    /// <paramref name="identity"/> is null.
    /// </summary>
    internal static NetworkListener QuicWithOptionalIdentity(
        string host,
        ushort port,
        NetworkServerIdentity? identity
    ) => new(NetworkTransportKind.Quic, host, port, "", identity, null, null);

    internal NetworkListener WithQuicIdentity(NetworkServerIdentity identity) =>
        Transport == NetworkTransportKind.Quic ? QuicWithOptionalIdentity(Host, Port, identity) : this;

    internal NetworkListener WithWebSocketSecurity(WebSocketServerSecurity security) =>
        Transport == NetworkTransportKind.WebSocket ? WebSocket(Host, Port, Path, security, AllowedOrigins) : this;

    /// <summary>
    /// A WebSocket listener on the IP address <paramref name="host"/>, serving <paramref name="path"/> with
    /// <paramref name="security"/>. Port 0 takes a free port.
    /// </summary>
    public static NetworkListener WebSocket(
        string host,
        ushort port,
        string path,
        WebSocketServerSecurity security,
        IReadOnlyList<string>? allowedOrigins = null
    ) =>
        new(
            NetworkTransportKind.WebSocket,
            host,
            port,
            path,
            null,
            security ?? throw new ArgumentNullException(nameof(security)),
            allowedOrigins
        );
}
