namespace Acacia.Engine.Networking;

public sealed class NetworkListener
{
    public NetworkTransportKind Transport { get; }
    public string Host { get; }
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
        if (port == 0)
            throw new ArgumentException("Server port must be non-zero.", nameof(port));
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

    public static NetworkListener Quic(ushort port, NetworkServerIdentity identity, string host = "[::]") =>
        new(
            NetworkTransportKind.Quic,
            host,
            port,
            "",
            identity ?? throw new ArgumentNullException(nameof(identity)),
            null,
            null
        );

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
