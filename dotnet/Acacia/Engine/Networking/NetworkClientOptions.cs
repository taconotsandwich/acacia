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
