using System.Globalization;

namespace Acacia.Engine.Networking;

/// <summary>
/// Names one connection of the session that gave it out. A game gets one from the session and cannot make one.
/// </summary>
public readonly struct ConnectionId : IEquatable<ConnectionId>
{
    /// <summary>The number that names the connection on the wire and in the C ABI.</summary>
    internal readonly ulong Raw;

    internal ConnectionId(ulong raw)
    {
        Raw = raw;
    }

    /// <summary>Sentinel "no connection". Equal to <c>default(ConnectionId)</c>.</summary>
    public static ConnectionId None => new(0);

    public bool IsValid => Raw != 0;

    public bool Equals(ConnectionId other) => Raw == other.Raw;

    public override bool Equals(object? obj) => obj is ConnectionId other && Equals(other);

    public override int GetHashCode() => Raw.GetHashCode();

    public override string ToString() => Raw.ToString(CultureInfo.InvariantCulture);

    public static bool operator ==(ConnectionId left, ConnectionId right) => left.Equals(right);

    public static bool operator !=(ConnectionId left, ConnectionId right) => !left.Equals(right);
}
