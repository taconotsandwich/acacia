using System.Runtime.InteropServices;

namespace Acacia.Engine.Mathematics;

/// <summary>A 2-component boolean vector matching the native <c>BVec2</c> FFI layout.</summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct BVec2 : IEquatable<BVec2>
{
    private readonly byte _x;
    private readonly byte _y;

    /// <summary>X component.</summary>
    public bool X => _x != 0;

    /// <summary>Y component.</summary>
    public bool Y => _y != 0;

    /// <summary>Creates a boolean vector from its components.</summary>
    public BVec2(bool x, bool y)
    {
        _x = x ? (byte)1 : (byte)0;
        _y = y ? (byte)1 : (byte)0;
    }

    /// <summary>(false, false).</summary>
    public static BVec2 False => new(false, false);

    /// <summary>(true, true).</summary>
    public static BVec2 True => new(true, true);

    /// <summary>True if any component is true.</summary>
    public bool Any => X || Y;

    /// <summary>True if all components are true.</summary>
    public bool All => X && Y;

    public bool Equals(BVec2 other) => X == other.X && Y == other.Y;

    public override bool Equals(object? obj) => obj is BVec2 v && Equals(v);

    public override int GetHashCode() => HashCode.Combine(X, Y);

    public static bool operator ==(BVec2 a, BVec2 b) => a.Equals(b);

    public static bool operator !=(BVec2 a, BVec2 b) => !a.Equals(b);

    public override string ToString() => $"BVec2({X}, {Y})";
}
