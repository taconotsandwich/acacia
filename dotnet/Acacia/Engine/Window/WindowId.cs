namespace Acacia.Engine.Window;

/// <summary>Stable runtime id for a native window.</summary>
public readonly struct WindowId : IEquatable<WindowId>
{
    /// <summary>The primary runtime window id.</summary>
    public static WindowId Primary { get; } = new(0);

    /// <summary>Raw native window id value.</summary>
    public ulong Value { get; }

    public WindowId(ulong value)
    {
        Value = value;
    }

    public bool Equals(WindowId other) => Value == other.Value;

    public override bool Equals(object? obj) => obj is WindowId other && Equals(other);

    public override int GetHashCode() => Value.GetHashCode();

    public static bool operator ==(WindowId left, WindowId right) => left.Equals(right);

    public static bool operator !=(WindowId left, WindowId right) => !left.Equals(right);

    public override string ToString() => Value.ToString();
}
