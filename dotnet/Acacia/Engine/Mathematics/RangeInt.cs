namespace Acacia.Engine.Mathematics;

/// <summary>Represents a contiguous integer range defined by a start index and length.</summary>
public readonly struct RangeInt : IEquatable<RangeInt>
{
    /// <summary>Starting index of the range.</summary>
    public int Start { get; }

    /// <summary>Number of elements in the range.</summary>
    public int Length { get; }

    /// <summary>Creates a range from a start index and length.</summary>
    public RangeInt(int start, int length)
    {
        Start = start;
        Length = length;
    }

    /// <summary>Exclusive end index of the range (Start + Length).</summary>
    public int End => Start + Length;

    public bool Equals(RangeInt other) => Start == other.Start && Length == other.Length;

    public override bool Equals(object? obj) => obj is RangeInt r && Equals(r);

    public override int GetHashCode() => HashCode.Combine(Start, Length);

    public static bool operator ==(RangeInt a, RangeInt b) => a.Equals(b);

    public static bool operator !=(RangeInt a, RangeInt b) => !a.Equals(b);

    public override string ToString() => $"RangeInt({Start}, {Length})";
}
