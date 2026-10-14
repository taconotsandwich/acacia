namespace Acacia.Engine.Networking;

public sealed class WebSocketServerSecurity
{
    internal uint Mode { get; }
    internal NetworkServerIdentity? Identity { get; }

    private WebSocketServerSecurity(uint mode, NetworkServerIdentity? identity = null)
    {
        Mode = mode;
        Identity = identity;
    }

    public static WebSocketServerSecurity LocalDevelopment() => new(0);

    public static WebSocketServerSecurity Tls(NetworkServerIdentity identity) =>
        new(1, identity ?? throw new ArgumentNullException(nameof(identity)));

    public static WebSocketServerSecurity BehindTlsProxy() => new(2);
}
