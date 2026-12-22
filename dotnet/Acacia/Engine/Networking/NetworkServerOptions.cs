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

/// <summary>Explicit server startup options.</summary>
public sealed class NetworkServerOptions
{
    public IReadOnlyList<NetworkListener> Listeners { get; }
    public JoinTicketAuthenticator Authenticator { get; }
    public NetworkTransportKind Transport =>
        Listeners.Count == 1 ? Listeners[0].Transport : NetworkTransportKind.MultipleListeners;

    private NetworkServerOptions(JoinTicketAuthenticator authenticator, NetworkListener[] listeners)
    {
        ArgumentNullException.ThrowIfNull(authenticator);
        ArgumentNullException.ThrowIfNull(listeners);
        if (listeners.Length is < 1 or > 8 || listeners.Any(listener => listener is null))
            throw new ArgumentException("A server requires 1 to 8 listeners.", nameof(listeners));
        Authenticator = authenticator;
        Listeners = Array.AsReadOnly(listeners.ToArray());
    }

    public static NetworkServerOptions Listen(
        JoinTicketAuthenticator authenticator,
        params NetworkListener[] listeners
    ) => new(authenticator, listeners);

    public static NetworkServerOptions Quic(
        ushort port,
        NetworkServerIdentity identity,
        JoinTicketAuthenticator authenticator,
        string host = "[::]"
    ) => Listen(authenticator, NetworkListener.Quic(port, identity, host));

    public static NetworkServerOptions WebSocket(
        ushort port,
        JoinTicketAuthenticator authenticator,
        string host = "127.0.0.1",
        string path = "/",
        WebSocketServerSecurity? security = null,
        IReadOnlyList<string>? allowedOrigins = null
    ) => Listen(authenticator, NetworkListener.WebSocket(port, host, path, security, allowedOrigins));
}
