using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// A 2D axis-aligned rectangle defined by its origin (the minimum corner) and size.
/// A rectangle with a negative width or height is empty: it contains no point and overlaps nothing.
/// </summary>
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

    /// <summary>A zero-sized rectangle at the origin.</summary>
    public static Rect Zero => new(0f, 0f, 0f, 0f);

    /// <summary>Creates a rectangle from its origin and size.</summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A number is not finite.
    /// </exception>
    public Rect(float x, float y, float width, float height)
    {
        X = RuntimeReferenceGuards.RequireFinite(x, nameof(x));
        Y = RuntimeReferenceGuards.RequireFinite(y, nameof(y));
        Width = RuntimeReferenceGuards.RequireFinite(width, nameof(width));
        Height = RuntimeReferenceGuards.RequireFinite(height, nameof(height));
    }

    /// <summary>
    /// Creates a rectangle from its minimum and maximum corners; it is empty when <paramref name="min"/>
    /// passes <paramref name="max"/> on an axis.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A number is not finite.
    /// </exception>
    public static Rect FromMinMax(Vector2 min, Vector2 max)
    {
        RuntimeReferenceGuards.RequireFinite(min, nameof(min));
        RuntimeReferenceGuards.RequireFinite(max, nameof(max));
        return new(min.X, min.Y, max.X - min.X, max.Y - min.Y);
    }

    /// <summary>
    /// Creates a rectangle from its center and half-extents; it is empty when a half extent is negative.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A number is not finite.
    /// </exception>
    public static Rect FromCenterHalfExtents(Vector2 center, Vector2 halfExtents)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireFinite(halfExtents, nameof(halfExtents));
        return FromMinMax(center - halfExtents, center + halfExtents);
    }

    /// <summary>
    /// Creates a rectangle from its center and full size; it is empty when a side is negative.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A number is not finite.
    /// </exception>
    public static Rect FromCenterSize(Vector2 center, Vector2 size)
    {
        RuntimeReferenceGuards.RequireFinite(size, nameof(size));
        return FromCenterHalfExtents(center, size * 0.5f);
    }

    /// <summary>The origin <c>(X, Y)</c>.</summary>
    public Vector2 Position => new(X, Y);

    /// <summary>The extent <c>(Width, Height)</c>.</summary>
    public Vector2 Size => new(Width, Height);

    /// <summary>Half the extent, <c>Size * 0.5f</c>.</summary>
    public Vector2 HalfExtents => Size * 0.5f;

    /// <summary>The minimum corner <c>(X, Y)</c>.</summary>
    public Vector2 Min => Position;

    /// <summary>The maximum corner <c>(X + Width, Y + Height)</c>.</summary>
    public Vector2 Max => new(X + Width, Y + Height);

    /// <summary>The geometric center of the rectangle.</summary>
    public Vector2 Center => new(X + Width * 0.5f, Y + Height * 0.5f);

    /// <summary><c>Width * Height</c>, or <c>0</c> when the rectangle is empty.</summary>
    public float Area => IsEmpty ? 0f : Width * Height;

    /// <summary>Whether the width or the height is negative.</summary>
    public bool IsEmpty => Width < 0f || Height < 0f;

    /// <summary>
    /// The smallest rectangle enclosing this one and <paramref name="other"/>. An empty rectangle adds nothing.
    /// </summary>
    public Rect Union(Rect other)
    {
        if (IsEmpty)
            return other;
        if (other.IsEmpty)
            return this;
        return FromMinMax(Vector2.Min(Min, other.Min), Vector2.Max(Max, other.Max));
    }

    /// <summary>
    /// This rectangle grown to contain <paramref name="point"/>; the zero-sized rectangle at
    /// <paramref name="point"/> when this one is empty.
    /// </summary>
    public Rect MergedWithPoint(Vector2 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        if (IsEmpty)
            return FromMinMax(point, point);
        return FromMinMax(Vector2.Min(Min, point), Vector2.Max(Max, point));
    }

    /// <summary>Clamps <paramref name="point"/> to the nearest point inside this rectangle.</summary>
    public Vector2 ClosestPoint(Vector2 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        if (IsEmpty)
            throw new InvalidOperationException("Cannot compute the closest point of an empty Rect.");
        return Vector2.Clamp(point, Min, Max);
    }

    /// <summary>Whether <paramref name="point"/> lies inside this rectangle, edges included.</summary>
    public bool Contains(Vector2 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        return point.X >= X && point.X <= X + Width && point.Y >= Y && point.Y <= Y + Height;
    }

    /// <summary>
    /// Whether <paramref name="point"/> lies inside <c>[Min, Max)</c>: the minimum edges are inside and the
    /// maximum edges are not.
    /// </summary>
    public bool ContainsHalfOpen(Vector2 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        return point.X >= X && point.X < X + Width && point.Y >= Y && point.Y < Y + Height;
    }

    /// <summary>Whether this rectangle overlaps <paramref name="other"/>, touching edges included.</summary>
    public bool Intersects(Rect other) =>
        !IsEmpty
        && !other.IsEmpty
        && X <= other.X + other.Width
        && X + Width >= other.X
        && Y <= other.Y + other.Height
        && Y + Height >= other.Y;

    /// <summary>Whether this rectangle overlaps <paramref name="other"/> by more than a shared edge.</summary>
    public bool IntersectsOpen(Rect other) =>
        !IsEmpty
        && !other.IsEmpty
        && X < other.X + other.Width
        && X + Width > other.X
        && Y < other.Y + other.Height
        && Y + Height > other.Y;

    /// <summary>
    /// Whether this rectangle overlaps the circle at <paramref name="center"/> with <paramref name="radius"/>,
    /// touching included.
    /// </summary>
    public bool IntersectsCircle(Vector2 center, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        if (IsEmpty)
            return false;
        return Vector2.DistanceSquared(Vector2.Clamp(center, Min, Max), center) <= radius * radius;
    }

    public bool Equals(Rect other) => X == other.X && Y == other.Y && Width == other.Width && Height == other.Height;

    public override bool Equals(object? obj) => obj is Rect r && Equals(r);

    public override int GetHashCode() => HashCode.Combine(X, Y, Width, Height);

    public static bool operator ==(Rect a, Rect b) => a.Equals(b);

    public static bool operator !=(Rect a, Rect b) => !a.Equals(b);

    public override string ToString() => $"Rect({X:F2}, {Y:F2}, {Width:F2}, {Height:F2})";
}
