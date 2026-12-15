using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>An integer 3D vector for grid coordinates and cell addressing.</summary>
public readonly struct Vector3Int : IEquatable<Vector3Int>
{
    /// <summary>X component.</summary>
    public int X { get; }

    /// <summary>Y component.</summary>
    public int Y { get; }

    /// <summary>Z component.</summary>
    public int Z { get; }

    /// <summary>Creates a vector from its components.</summary>
    public Vector3Int(int x, int y, int z)
    {
        X = x;
        Y = y;
        Z = z;
    }

    /// <summary>(0, 0, 0).</summary>
    public static Vector3Int Zero => new(0, 0, 0);

    /// <summary>(1, 1, 1).</summary>
    public static Vector3Int One => new(1, 1, 1);

    /// <summary>(0, 1, 0).</summary>
    public static Vector3Int Up => new(0, 1, 0);

    /// <summary>(1, 0, 0).</summary>
    public static Vector3Int Right => new(1, 0, 0);

    /// <summary>(0, 0, 1), the node forward axis.</summary>
    public static Vector3Int Forward => new(0, 0, 1);

    public static Vector3Int operator +(Vector3Int a, Vector3Int b) => new(a.X + b.X, a.Y + b.Y, a.Z + b.Z);

    public static Vector3Int operator -(Vector3Int a, Vector3Int b) => new(a.X - b.X, a.Y - b.Y, a.Z - b.Z);

    public static Vector3Int operator -(Vector3Int a) => new(-a.X, -a.Y, -a.Z);

    public static Vector3Int operator *(Vector3Int a, int scale) => new(a.X * scale, a.Y * scale, a.Z * scale);

    /// <summary>The component-wise minimum of two vectors.</summary>
    public static Vector3Int Min(Vector3Int a, Vector3Int b) =>
        new(Math.Min(a.X, b.X), Math.Min(a.Y, b.Y), Math.Min(a.Z, b.Z));

    /// <summary>The component-wise maximum of two vectors.</summary>
    public static Vector3Int Max(Vector3Int a, Vector3Int b) =>
        new(Math.Max(a.X, b.X), Math.Max(a.Y, b.Y), Math.Max(a.Z, b.Z));

    /// <summary>Rounds each component of a finite vector down to an integer.</summary>
    public static Vector3Int FloorToInt(Vector3 value)
    {
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        return new((int)MathF.Floor(value.X), (int)MathF.Floor(value.Y), (int)MathF.Floor(value.Z));
    }

    /// <summary>The vector as floating-point components.</summary>
    public Vector3 ToVector3() => new(X, Y, Z);

    public bool Equals(Vector3Int other) => X == other.X && Y == other.Y && Z == other.Z;

    public override bool Equals(object? obj) => obj is Vector3Int v && Equals(v);

    public override int GetHashCode() => HashCode.Combine(X, Y, Z);

    public static bool operator ==(Vector3Int a, Vector3Int b) => a.Equals(b);

    public static bool operator !=(Vector3Int a, Vector3Int b) => !a.Equals(b);

    public override string ToString() => $"Vector3Int({X}, {Y}, {Z})";
}
