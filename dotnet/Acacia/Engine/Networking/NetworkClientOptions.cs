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

/// <summary>Explicit client startup options.</summary>
public sealed class NetworkClientOptions
{
    public required NetworkEndpoint Endpoint { get; init; }
    public required NetworkCredentials Credentials { get; init; }
    public QuicClientTrust? QuicTrust { get; init; }
    public NetworkCredentialTransportPolicy CredentialTransportPolicy { get; init; } =
        NetworkCredentialTransportPolicy.RequireEncryption;

    /// <summary>
    /// The server the launch values name, which <paramref name="credentials"/> are presented to.
    /// </summary>
    /// <remarks>
    /// <para>
    /// <c>net.connect</c> is one <c>quic://&lt;host&gt;:&lt;port&gt;</c>, <c>ws://&lt;host&gt;:&lt;port&gt;[/path]</c>
    /// or <c>wss://&lt;host&gt;:&lt;port&gt;[/path]</c> endpoint. The host of a QUIC endpoint is also the name the
    /// server's certificate has to be valid for. A WebSocket endpoint has the credential policy
    /// <see cref="WebSocket"/> gives it. The key is required.
    /// </para>
    /// <para>
    /// <c>net.quic.trust</c> is <c>webpki</c>, which is also the meaning of a missing key, or
    /// <c>pin:&lt;certificate&gt;</c>: the one DER certificate to trust, in base64url without padding. It is read only
    /// for a QUIC endpoint.
    /// </para>
    /// </remarks>
    /// <exception cref="ArgumentNullException"><paramref name="credentials"/> is null.</exception>
    /// <exception cref="NetException">
    /// A launch value does not have its form. The message names the key and not the value, because a launch value can
    /// be a secret.
    /// </exception>
    public static NetworkClientOptions FromLaunch(NetworkCredentials credentials)
    {
        ArgumentNullException.ThrowIfNull(credentials);
        return NetworkLaunch.ClientOptions(credentials);
    }

    public static NetworkClientOptions Quic(
        NetworkEndpoint endpoint,
        QuicClientTrust trust,
        NetworkCredentials credentials
    )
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
        NetworkCredentialTransportPolicy? credentialTransportPolicy = null
    )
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
                credentialTransportPolicy
            ),
        };
    }
}
