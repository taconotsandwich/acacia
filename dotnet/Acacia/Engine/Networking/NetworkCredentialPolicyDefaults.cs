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

internal static class NetworkCredentialPolicyDefaults
{
    internal static NetworkCredentialTransportPolicy ForWebSocket(
        bool secure,
        string host,
        NetworkCredentialTransportPolicy? requested
    )
    {
        if (requested.HasValue)
            return requested.Value;
        return !secure && NetworkEndpoint.IsLoopbackHost(host)
            ? NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment
            : NetworkCredentialTransportPolicy.RequireEncryption;
    }
}
