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
        ArgumentNullException.ThrowIfNull(path);
        Transport = transport;
        Host = host.Trim();
        Port = port;
        Path = path;
        Identity = identity;
        WebSocketSecurity = security;
        AllowedOrigins = Array.AsReadOnly(allowedOrigins?.ToArray() ?? Array.Empty<string>());
    }

    /// <summary>A QUIC listener. Port 0 takes a free port.</summary>
    public static NetworkListener Quic(ushort port, NetworkServerIdentity identity, string host = "[::]") =>
        QuicWithOptionalIdentity(port, host, identity ?? throw new ArgumentNullException(nameof(identity)));

    /// <summary>
    /// A QUIC listener that <see cref="NetworkServerOptions.WithQuicIdentity"/> has to complete before a start when
    /// <paramref name="identity"/> is null.
    /// </summary>
    internal static NetworkListener QuicWithOptionalIdentity(
        ushort port,
        string host,
        NetworkServerIdentity? identity
    ) => new(NetworkTransportKind.Quic, host, port, "", identity, null, null);

    internal NetworkListener WithQuicIdentity(NetworkServerIdentity identity) =>
        Transport == NetworkTransportKind.Quic ? QuicWithOptionalIdentity(Port, Host, identity) : this;

    internal NetworkListener WithWebSocketSecurity(WebSocketServerSecurity security) =>
        Transport == NetworkTransportKind.WebSocket ? WebSocket(Port, Host, Path, security, AllowedOrigins) : this;

    /// <summary>A WebSocket listener. Port 0 takes a free port.</summary>
    public static NetworkListener WebSocket(
        ushort port,
        string host = "127.0.0.1",
        string path = "/",
        WebSocketServerSecurity? security = null,
        IReadOnlyList<string>? allowedOrigins = null
    ) =>
        new(
            NetworkTransportKind.WebSocket,
            host,
            port,
            path,
            null,
            security ?? WebSocketServerSecurity.LocalDevelopment(),
            allowedOrigins
        );
}
