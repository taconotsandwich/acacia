using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Mathematics;

/// <summary>A 2D axis-aligned bounding box defined by its minimum and maximum corners.</summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct Aabb2D : IEquatable<Aabb2D>
{
    /// <summary>Minimum corner.</summary>
    public Vector2 Min { get; }

    /// <summary>Maximum corner.</summary>
    public Vector2 Max { get; }

    /// <summary>A zero-sized box at the origin.</summary>
    public static Aabb2D Zero => new(Vector2.Zero, Vector2.Zero, validateOrder: false);

    /// <summary>
    /// An empty inverted box suitable as an identity for <see cref="Union"/> and <see cref="MergedWithPoint"/>.
    /// </summary>
    public static Aabb2D Empty =>
        new(
            new Vector2(float.PositiveInfinity, float.PositiveInfinity),
            new Vector2(float.NegativeInfinity, float.NegativeInfinity),
            validateOrder: false
        );

    private Aabb2D(Vector2 min, Vector2 max, bool validateOrder)
    {
        if (validateOrder)
        {
            RuntimeReferenceGuards.RequireFinite(min, nameof(min));
            RuntimeReferenceGuards.RequireFinite(max, nameof(max));
            if (min.X > max.X || min.Y > max.Y)
            {
                throw new ArgumentException(
                    $"{nameof(min)} must be less than or equal to {nameof(max)} componentwise.",
                    nameof(min)
                );
            }
        }

        Min = min;
        Max = max;
    }

    /// <summary>Constructs an <see cref="Aabb2D"/> from finite minimum and maximum corners.</summary>
    public Aabb2D(Vector2 min, Vector2 max)
        : this(min, max, validateOrder: true) { }

    /// <summary>Constructs an <see cref="Aabb2D"/> from finite minimum and maximum corners.</summary>
    public static Aabb2D FromMinMax(Vector2 min, Vector2 max) => new(min, max);

    /// <summary>Constructs an <see cref="Aabb2D"/> from its center and non-negative half-extents.</summary>
    public static Aabb2D FromCenterHalfExtents(Vector2 center, Vector2 halfExtents)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireFinite(halfExtents, nameof(halfExtents));
        RuntimeReferenceGuards.RequireNonNegative(halfExtents.X, nameof(halfExtents));
        RuntimeReferenceGuards.RequireNonNegative(halfExtents.Y, nameof(halfExtents));
        return new(center - halfExtents, center + halfExtents);
    }

    /// <summary>Constructs an <see cref="Aabb2D"/> from its center and non-negative full size.</summary>
    public static Aabb2D FromCenterSize(Vector2 center, Vector2 size)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireFinite(size, nameof(size));
        RuntimeReferenceGuards.RequireNonNegative(size.X, nameof(size));
        RuntimeReferenceGuards.RequireNonNegative(size.Y, nameof(size));
        Vector2 halfExtents = size * 0.5f;
        return new(center - halfExtents, center + halfExtents);
    }

    /// <summary>Constructs an <see cref="Aabb2D"/> from an origin/size <see cref="Rect"/>.</summary>
    public static Aabb2D FromRect(Rect rect)
    {
        RuntimeReferenceGuards.RequireFinite(rect.X, nameof(rect));
        RuntimeReferenceGuards.RequireFinite(rect.Y, nameof(rect));
        RuntimeReferenceGuards.RequireNonNegative(rect.Width, nameof(rect));
        RuntimeReferenceGuards.RequireNonNegative(rect.Height, nameof(rect));
        var min = new Vector2(rect.X, rect.Y);
        var max = new Vector2(rect.X + rect.Width, rect.Y + rect.Height);
        return new(min, max);
    }

    /// <summary>The geometric center of the box.</summary>
    public Vector2 Center => (Min + Max) * 0.5f;

    /// <summary>The full size (<c>Max - Min</c>) of the box.</summary>
    public Vector2 Size => Max - Min;

    /// <summary>The symmetric half-extents (<c>Size * 0.5f</c>) of the box.</summary>
    public Vector2 HalfExtents => (Max - Min) * 0.5f;

    /// <summary>The width (<c>Max.X - Min.X</c>) of the box.</summary>
    public float Width => Max.X - Min.X;

    /// <summary>The height (<c>Max.Y - Min.Y</c>) of the box.</summary>
    public float Height => Max.Y - Min.Y;

    /// <summary>The area (<c>Width * Height</c>) of the box, or <c>0</c> when empty.</summary>
    public float Area => IsEmpty ? 0.0f : Width * Height;

    /// <summary>Whether the box is empty (<c>Min.X &gt; Max.X || Min.Y &gt; Max.Y</c>).</summary>
    public bool IsEmpty => Min.X > Max.X || Min.Y > Max.Y;

    /// <summary>
    /// Returns the smallest <see cref="Aabb2D"/> enclosing both this box and <paramref name="other"/>.
    /// </summary>
    public Aabb2D Union(Aabb2D other)
    {
        if (IsEmpty)
            return other;
        if (other.IsEmpty)
            return this;
        RequireFiniteCorners(nameof(Aabb2D));
        other.RequireFiniteCorners(nameof(other));
        return new(Vector2.Min(Min, other.Min), Vector2.Max(Max, other.Max), validateOrder: false);
    }

    /// <summary>Returns this box expanded to contain <paramref name="point"/>.</summary>
    public Aabb2D MergedWithPoint(Vector2 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        if (IsEmpty)
            return new(point, point);
        RequireFiniteCorners(nameof(Aabb2D));
        return new(Vector2.Min(Min, point), Vector2.Max(Max, point));
    }

    /// <summary>Clamps <paramref name="point"/> to the nearest point inside this box.</summary>
    public Vector2 ClosestPoint(Vector2 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        if (IsEmpty)
            throw new InvalidOperationException("Cannot compute closest point on an empty Aabb2D.");
        RequireFiniteCorners(nameof(Aabb2D));
        return Vector2.Clamp(point, Min, Max);
    }

    /// <summary>Returns <c>true</c> when <paramref name="point"/> lies inside this box (inclusive of edges).</summary>
    public bool ContainsPoint(Vector2 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        if (IsEmpty)
            return false;
        RequireFiniteCorners(nameof(Aabb2D));
        return point.X >= Min.X && point.X <= Max.X && point.Y >= Min.Y && point.Y <= Max.Y;
    }

    /// <summary>
    /// Returns <c>true</c> when <paramref name="point"/> lies inside the half-open interval <c>[Min, Max)</c>.
    /// </summary>
    public bool ContainsHalfOpen(Vector2 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        if (IsEmpty)
            return false;
        RequireFiniteCorners(nameof(Aabb2D));
        return point.X >= Min.X && point.X < Max.X && point.Y >= Min.Y && point.Y < Max.Y;
    }

    /// <summary>
    /// Returns <c>true</c> when this box overlaps <paramref name="other"/> (inclusive of touching edges).
    /// </summary>
    public bool Intersects(Aabb2D other)
    {
        if (IsEmpty || other.IsEmpty)
            return false;
        RequireFiniteCorners(nameof(Aabb2D));
        other.RequireFiniteCorners(nameof(other));
        return Min.X <= other.Max.X && Max.X >= other.Min.X && Min.Y <= other.Max.Y && Max.Y >= other.Min.Y;
    }

    /// <summary>
    /// Returns <c>true</c> when this box strictly overlaps <paramref name="other"/> (excluding edge-only touch).
    /// </summary>
    public bool IntersectsOpen(Aabb2D other)
    {
        if (IsEmpty || other.IsEmpty)
            return false;
        RequireFiniteCorners(nameof(Aabb2D));
        other.RequireFiniteCorners(nameof(other));
        return Min.X < other.Max.X && Max.X > other.Min.X && Min.Y < other.Max.Y && Max.Y > other.Min.Y;
    }

    /// <summary>
    /// Returns <c>true</c> when this box intersects a circle at <paramref name="center"/>
    /// with <paramref name="radius"/>.
    /// </summary>
    public bool IntersectsCircle(Vector2 center, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        if (IsEmpty)
            return false;
        RequireFiniteCorners(nameof(Aabb2D));
        Vector2 closest = Vector2.Clamp(center, Min, Max);
        return Vector2.DistanceSquared(closest, center) <= radius * radius;
    }

    /// <summary>Converts this box to an origin/size <see cref="Rect"/>.</summary>
    public Rect ToRect()
    {
        if (IsEmpty)
            return new Rect(0.0f, 0.0f, 0.0f, 0.0f);
        RequireFiniteCorners(nameof(Aabb2D));
        return new Rect(Min.X, Min.Y, Max.X - Min.X, Max.Y - Min.Y);
    }

    public bool Equals(Aabb2D other) => Min.Equals(other.Min) && Max.Equals(other.Max);

    public override bool Equals(object? obj) => obj is Aabb2D other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Min, Max);

    public override string ToString() => $"Aabb2D(min={Min}, max={Max})";

    public static bool operator ==(Aabb2D left, Aabb2D right) => left.Equals(right);

    public static bool operator !=(Aabb2D left, Aabb2D right) => !left.Equals(right);

    private void RequireFiniteCorners(string name)
    {
        RuntimeReferenceGuards.RequireFinite(Min, $"{name}.{nameof(Min)}");
        RuntimeReferenceGuards.RequireFinite(Max, $"{name}.{nameof(Max)}");
    }
}
