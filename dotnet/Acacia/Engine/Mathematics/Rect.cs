namespace Acacia.Engine.Mathematics;

/// <summary>Represents a 2D axis-aligned rectangle defined by position and size.</summary>
public readonly struct Rect : IEquatable<Rect>
{
    /// <summary>X coordinate of the rectangle origin.</summary>
    public float X { get; }

    /// <summary>Y coordinate of the rectangle origin.</summary>
    public float Y { get; }

    /// <summary>Width of the rectangle.</summary>
    public float Width { get; }

    /// <summary>Height of the rectangle.</summary>
    public float Height { get; }

    /// <summary>Creates a rectangle from position and size.</summary>
    public Rect(float x, float y, float width, float height)
    {
        X = x;
        Y = y;
        Width = width;
        Height = height;
    }

    public bool Equals(Rect other) => X == other.X && Y == other.Y && Width == other.Width && Height == other.Height;

    public override bool Equals(object? obj) => obj is Rect r && Equals(r);

    public override int GetHashCode() => HashCode.Combine(X, Y, Width, Height);

    public static bool operator ==(Rect a, Rect b) => a.Equals(b);

    public static bool operator !=(Rect a, Rect b) => !a.Equals(b);

    public override string ToString() => $"Rect({X:F2}, {Y:F2}, {Width:F2}, {Height:F2})";
}
