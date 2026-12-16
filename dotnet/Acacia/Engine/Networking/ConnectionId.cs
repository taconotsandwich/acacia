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

/// <summary>
/// Opaque identifier for a network connection. The underlying value is an
/// engine-side connection value; treat it as a token, not a pointer.
/// </summary>
public readonly struct ConnectionId : IEquatable<ConnectionId>
{
    public readonly ulong Raw;

    public ConnectionId(ulong raw)
    {
        Raw = raw;
    }

    /// <summary>Sentinel "no connection". Equal to <c>default(ConnectionId)</c>.</summary>
    public static ConnectionId None => new(0);

    public bool IsValid => Raw != 0;

    public bool Equals(ConnectionId other) => Raw == other.Raw;

    public override bool Equals(object? obj) => obj is ConnectionId other && Equals(other);

    public override int GetHashCode() => Raw.GetHashCode();

    public override string ToString() => $"ConnectionId({Raw})";

    public static bool operator ==(ConnectionId left, ConnectionId right) => left.Equals(right);

    public static bool operator !=(ConnectionId left, ConnectionId right) => !left.Equals(right);
}
