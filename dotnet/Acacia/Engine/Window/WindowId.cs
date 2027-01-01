namespace Acacia.Engine.Window;

/// <summary>
/// Names one of the game's windows for as long as the game runs. The engine never gives the id of a closed window to
/// another one, and a script cannot make one from a number. <c>default</c> is the primary window.
/// </summary>
public readonly struct WindowId : IEquatable<WindowId>
{
    /// <summary>The primary runtime window id.</summary>
    public static WindowId Primary { get; } = new(0);

    /// <summary>The id as a number, to log or to show.</summary>
    public ulong Value { get; }

    internal WindowId(ulong value)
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
