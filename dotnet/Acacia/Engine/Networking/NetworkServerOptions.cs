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
    internal const int MaxListeners = 8;

    public IReadOnlyList<NetworkListener> Listeners { get; }
    public JoinTicketAuthenticator Authenticator { get; }
    public NetworkTransportKind Transport =>
        Listeners.Count == 1 ? Listeners[0].Transport : NetworkTransportKind.MultipleListeners;

    /// <summary>
    /// The DER certificate generated for <c>net.quic.identity=dev</c>, which a client has to be told because nothing
    /// else vouches for it.
    /// </summary>
    internal byte[]? DevelopmentCertificate { get; }

    internal NetworkServerOptions(
        JoinTicketAuthenticator authenticator,
        NetworkListener[] listeners,
        byte[]? developmentCertificate = null
    )
    {
        ArgumentNullException.ThrowIfNull(authenticator);
        ArgumentNullException.ThrowIfNull(listeners);
        if (listeners.Length is < 1 or > MaxListeners || listeners.Any(listener => listener is null))
            throw new ArgumentException("A server requires 1 to 8 listeners.", nameof(listeners));
        Authenticator = authenticator;
        Listeners = Array.AsReadOnly(listeners.ToArray());
        DevelopmentCertificate = developmentCertificate;
    }

    /// <summary>
    /// The listeners the launch values describe, which admit the clients <paramref name="authenticator"/> accepts.
    /// </summary>
    /// <remarks>
    /// <para>
    /// <c>net.listen</c> is 1 to 8 endpoints separated by commas, each <c>quic://&lt;ip&gt;:&lt;port&gt;</c> or
    /// <c>ws://&lt;ip&gt;:&lt;port&gt;[/path]</c>. Port 0 takes a free port. The key is required.
    /// </para>
    /// <para>
    /// <c>net.quic.identity</c> is <c>dev</c>, a self-signed identity generated for <c>localhost</c>,
    /// <c>127.0.0.1</c> and <c>::1</c>, or <c>&lt;certificate file&gt;,&lt;key file&gt;</c> in PEM. Without the key, a
    /// QUIC listener starts only after <see cref="WithQuicIdentity"/> gave it an identity. The certificate of a
    /// generated identity is published as <c>net.quic.pin</c> when a server or host starts with it.
    /// </para>
    /// <para>
    /// <c>net.ws.origins</c> is the browser origins every WebSocket listener accepts, separated by commas.
    /// </para>
    /// <para>
    /// The keys of a transport that <c>net.listen</c> does not name are not read. A WebSocket listener has the local
    /// development security, which refuses an address that is not loopback, until
    /// <see cref="WithWebSocketSecurity"/> replaces it.
    /// </para>
    /// </remarks>
    /// <exception cref="ArgumentNullException"><paramref name="authenticator"/> is null.</exception>
    /// <exception cref="NetException">
    /// A launch value does not have its form, or an identity file cannot be read. The message names the key and not
    /// the value, because a launch value can be a secret.
    /// </exception>
    /// <exception cref="PlatformNotSupportedException">This is a browser build, which cannot listen.</exception>
    public static NetworkServerOptions FromLaunch(JoinTicketAuthenticator authenticator)
    {
#if ACACIA_BROWSER
        throw new PlatformNotSupportedException("Browser builds cannot start a network server.");
#else
        ArgumentNullException.ThrowIfNull(authenticator);
        return NetworkLaunch.ServerOptions(authenticator);
#endif
    }

    /// <summary>
    /// New options with <paramref name="identity"/> on every QUIC listener, in place of the one it has.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="identity"/> is null.</exception>
    public NetworkServerOptions WithQuicIdentity(NetworkServerIdentity identity)
    {
        ArgumentNullException.ThrowIfNull(identity);
        return new(Authenticator, Listeners.Select(listener => listener.WithQuicIdentity(identity)).ToArray());
    }

    /// <summary>
    /// New options with <paramref name="security"/> on every WebSocket listener, in place of the one it has.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="security"/> is null.</exception>
    public NetworkServerOptions WithWebSocketSecurity(WebSocketServerSecurity security)
    {
        ArgumentNullException.ThrowIfNull(security);
        return new(
            Authenticator,
            Listeners.Select(listener => listener.WithWebSocketSecurity(security)).ToArray(),
            DevelopmentCertificate
        );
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
