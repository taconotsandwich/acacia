using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>An integer 2D vector for grid coordinates and tile addressing.</summary>
public readonly struct Vector2Int : IEquatable<Vector2Int>
{
    /// <summary>X component.</summary>
    public int X { get; }

    /// <summary>Y component.</summary>
    public int Y { get; }

    /// <summary>Creates a vector from its components.</summary>
    public Vector2Int(int x, int y)
    {
        X = x;
        Y = y;
    }

    /// <summary>(0, 0).</summary>
    public static Vector2Int Zero => new(0, 0);

    /// <summary>(1, 1).</summary>
    public static Vector2Int One => new(1, 1);

    /// <summary>(0, 1).</summary>
    public static Vector2Int Up => new(0, 1);

    /// <summary>(1, 0).</summary>
    public static Vector2Int Right => new(1, 0);

    public static Vector2Int operator +(Vector2Int a, Vector2Int b) => new(a.X + b.X, a.Y + b.Y);

    public static Vector2Int operator -(Vector2Int a, Vector2Int b) => new(a.X - b.X, a.Y - b.Y);

    public static Vector2Int operator -(Vector2Int a) => new(-a.X, -a.Y);

    public static Vector2Int operator *(Vector2Int a, int scale) => new(a.X * scale, a.Y * scale);

    /// <summary>The component-wise minimum of two vectors.</summary>
    public static Vector2Int Min(Vector2Int a, Vector2Int b) => new(Math.Min(a.X, b.X), Math.Min(a.Y, b.Y));

    /// <summary>The component-wise maximum of two vectors.</summary>
    public static Vector2Int Max(Vector2Int a, Vector2Int b) => new(Math.Max(a.X, b.X), Math.Max(a.Y, b.Y));

    /// <summary>Rounds each component of a finite vector down to an integer.</summary>
    public static Vector2Int FloorToInt(Vector2 value)
    {
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        return new((int)MathF.Floor(value.X), (int)MathF.Floor(value.Y));
    }

    /// <summary>The vector as floating-point components.</summary>
    public Vector2 ToVector2() => new(X, Y);

    public bool Equals(Vector2Int other) => X == other.X && Y == other.Y;

    public override bool Equals(object? obj) => obj is Vector2Int v && Equals(v);

    public override int GetHashCode() => HashCode.Combine(X, Y);

    public static bool operator ==(Vector2Int a, Vector2Int b) => a.Equals(b);

    public static bool operator !=(Vector2Int a, Vector2Int b) => !a.Equals(b);

    public override string ToString() => $"Vector2Int({X}, {Y})";
}
