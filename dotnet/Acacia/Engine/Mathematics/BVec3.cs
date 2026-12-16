using System.Runtime.InteropServices;

namespace Acacia.Engine.Mathematics;

/// <summary>A 3-component boolean vector matching the native <c>BVec3</c> FFI layout.</summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct BVec3 : IEquatable<BVec3>
{
    private readonly byte _x;
    private readonly byte _y;
    private readonly byte _z;

    /// <summary>X component.</summary>
    public bool X => _x != 0;

    /// <summary>Y component.</summary>
    public bool Y => _y != 0;

    /// <summary>Z component.</summary>
    public bool Z => _z != 0;

    /// <summary>Creates a boolean vector from its components.</summary>
    public BVec3(bool x, bool y, bool z)
    {
        _x = x ? (byte)1 : (byte)0;
        _y = y ? (byte)1 : (byte)0;
        _z = z ? (byte)1 : (byte)0;
    }

    /// <summary>(false, false, false).</summary>
    public static BVec3 False => new(false, false, false);

    /// <summary>(true, true, true).</summary>
    public static BVec3 True => new(true, true, true);

    /// <summary>True if any component is true.</summary>
    public bool Any => X || Y || Z;

    /// <summary>True if all components are true.</summary>
    public bool All => X && Y && Z;

    public bool Equals(BVec3 other) => X == other.X && Y == other.Y && Z == other.Z;

    public override bool Equals(object? obj) => obj is BVec3 v && Equals(v);

    public override int GetHashCode() => HashCode.Combine(X, Y, Z);

    public static bool operator ==(BVec3 a, BVec3 b) => a.Equals(b);

    public static bool operator !=(BVec3 a, BVec3 b) => !a.Equals(b);

    public override string ToString() => $"BVec3({X}, {Y}, {Z})";
}
