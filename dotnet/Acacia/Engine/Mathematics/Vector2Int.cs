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

    public static Vector2Int operator +(Vector2Int a, Vector2Int b) => new(a.X + b.X, a.Y + b.Y);

    public static Vector2Int operator -(Vector2Int a, Vector2Int b) => new(a.X - b.X, a.Y - b.Y);

    public bool Equals(Vector2Int other) => X == other.X && Y == other.Y;

    public override bool Equals(object? obj) => obj is Vector2Int v && Equals(v);

    public override int GetHashCode() => HashCode.Combine(X, Y);

    public static bool operator ==(Vector2Int a, Vector2Int b) => a.Equals(b);

    public static bool operator !=(Vector2Int a, Vector2Int b) => !a.Equals(b);

    public override string ToString() => $"Vector2Int({X}, {Y})";
}
