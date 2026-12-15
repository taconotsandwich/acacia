using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Mathematics;

/// <summary>A 3D axis-aligned bounding box defined by its minimum and maximum corners.</summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct Aabb3D : IEquatable<Aabb3D>
{
    /// <summary>Minimum corner.</summary>
    public Vector3 Min { get; }

    /// <summary>Maximum corner.</summary>
    public Vector3 Max { get; }

    /// <summary>A zero-sized box at the origin.</summary>
    public static Aabb3D Zero => new(Vector3.Zero, Vector3.Zero, validateOrder: false);

    /// <summary>
    /// An empty inverted box suitable as an identity for <see cref="Union"/> and <see cref="MergedWithPoint"/>.
    /// </summary>
    public static Aabb3D Empty =>
        new(
            new Vector3(float.PositiveInfinity, float.PositiveInfinity, float.PositiveInfinity),
            new Vector3(float.NegativeInfinity, float.NegativeInfinity, float.NegativeInfinity),
            validateOrder: false
        );

    private Aabb3D(Vector3 min, Vector3 max, bool validateOrder)
    {
        if (validateOrder)
        {
            RuntimeReferenceGuards.RequireFinite(min, nameof(min));
            RuntimeReferenceGuards.RequireFinite(max, nameof(max));
            if (min.X > max.X || min.Y > max.Y || min.Z > max.Z)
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

    /// <summary>Constructs an <see cref="Aabb3D"/> from finite minimum and maximum corners.</summary>
    public Aabb3D(Vector3 min, Vector3 max)
        : this(min, max, validateOrder: true) { }

    /// <summary>Constructs an <see cref="Aabb3D"/> from finite minimum and maximum corners.</summary>
    public static Aabb3D FromMinMax(Vector3 min, Vector3 max) => new(min, max);

    /// <summary>Constructs an <see cref="Aabb3D"/> from its center and non-negative half-extents.</summary>
    public static Aabb3D FromCenterHalfExtents(Vector3 center, Vector3 halfExtents)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireFinite(halfExtents, nameof(halfExtents));
        RuntimeReferenceGuards.RequireNonNegative(halfExtents.X, nameof(halfExtents));
        RuntimeReferenceGuards.RequireNonNegative(halfExtents.Y, nameof(halfExtents));
        RuntimeReferenceGuards.RequireNonNegative(halfExtents.Z, nameof(halfExtents));
        return new(center - halfExtents, center + halfExtents);
    }

    /// <summary>Constructs an <see cref="Aabb3D"/> from its center and non-negative full size.</summary>
    public static Aabb3D FromCenterSize(Vector3 center, Vector3 size)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireFinite(size, nameof(size));
        RuntimeReferenceGuards.RequireNonNegative(size.X, nameof(size));
        RuntimeReferenceGuards.RequireNonNegative(size.Y, nameof(size));
        RuntimeReferenceGuards.RequireNonNegative(size.Z, nameof(size));
        Vector3 halfExtents = size * 0.5f;
        return new(center - halfExtents, center + halfExtents);
    }

    /// <summary>The geometric center of the box.</summary>
    public Vector3 Center => (Min + Max) * 0.5f;

    /// <summary>The symmetric half-extents (<c>Size * 0.5f</c>) of the box.</summary>
    public Vector3 HalfExtents => (Max - Min) * 0.5f;

    /// <summary>The full size (<c>Max - Min</c>) of the box.</summary>
    public Vector3 Size => Max - Min;

    /// <summary>Whether the box is empty (<c>Min.X &gt; Max.X || Min.Y &gt; Max.Y || Min.Z &gt; Max.Z</c>).</summary>
    public bool IsEmpty => Min.X > Max.X || Min.Y > Max.Y || Min.Z > Max.Z;

    /// <summary>Total surface area of the box faces, or <c>0</c> when empty.</summary>
    public float SurfaceArea
    {
        get
        {
            if (IsEmpty)
                return 0.0f;
            Vector3 s = Size;
            return 2.0f * (s.X * s.Y + s.Y * s.Z + s.Z * s.X);
        }
    }

    /// <summary>Volume of the box, or <c>0</c> when empty.</summary>
    public float Volume
    {
        get
        {
            if (IsEmpty)
                return 0.0f;
            Vector3 s = Size;
            return s.X * s.Y * s.Z;
        }
    }

    /// <summary>
    /// Returns the smallest <see cref="Aabb3D"/> enclosing both this box and <paramref name="other"/>.
    /// </summary>
    public Aabb3D Union(Aabb3D other)
    {
        if (IsEmpty)
            return other;
        if (other.IsEmpty)
            return this;
        RequireFiniteCorners(nameof(Aabb3D));
        other.RequireFiniteCorners(nameof(other));
        return new(Vector3.Min(Min, other.Min), Vector3.Max(Max, other.Max), validateOrder: false);
    }

    /// <summary>Returns this box expanded to contain <paramref name="point"/>.</summary>
    public Aabb3D MergedWithPoint(Vector3 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        if (IsEmpty)
            return new(point, point);
        RequireFiniteCorners(nameof(Aabb3D));
        return new(Vector3.Min(Min, point), Vector3.Max(Max, point));
    }

    /// <summary>Returns <c>true</c> when <paramref name="point"/> lies inside this box (inclusive of faces).</summary>
    public bool ContainsPoint(Vector3 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        if (IsEmpty)
            return false;
        RequireFiniteCorners(nameof(Aabb3D));
        return point.X >= Min.X
            && point.Y >= Min.Y
            && point.Z >= Min.Z
            && point.X <= Max.X
            && point.Y <= Max.Y
            && point.Z <= Max.Z;
    }

    /// <summary>
    /// Returns <c>true</c> when this box overlaps <paramref name="other"/> (inclusive of touching faces).
    /// </summary>
    public bool Intersects(Aabb3D other)
    {
        if (IsEmpty || other.IsEmpty)
            return false;
        RequireFiniteCorners(nameof(Aabb3D));
        other.RequireFiniteCorners(nameof(other));
        return Min.X <= other.Max.X
            && Max.X >= other.Min.X
            && Min.Y <= other.Max.Y
            && Max.Y >= other.Min.Y
            && Min.Z <= other.Max.Z
            && Max.Z >= other.Min.Z;
    }

    /// <summary>
    /// Returns <c>true</c> when this box intersects a sphere at <paramref name="center"/>
    /// with <paramref name="radius"/>.
    /// </summary>
    public bool IntersectsSphere(Vector3 center, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        if (IsEmpty)
            return false;
        RequireFiniteCorners(nameof(Aabb3D));
        Vector3 closest = Vector3.Clamp(center, Min, Max);
        return Vector3.DistanceSquared(closest, center) <= radius * radius;
    }

    /// <summary>Clamps <paramref name="point"/> to the nearest point inside this box.</summary>
    public Vector3 ClosestPoint(Vector3 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        if (IsEmpty)
            throw new InvalidOperationException("Cannot compute closest point on an empty Aabb3D.");
        RequireFiniteCorners(nameof(Aabb3D));
        return Vector3.Clamp(point, Min, Max);
    }

    /// <summary>Returns the eight corner points of the box.</summary>
    public Vector3[] Corners()
    {
        Vector3 mn = Min;
        Vector3 mx = Max;
        return
        [
            new Vector3(mn.X, mn.Y, mn.Z),
            new Vector3(mx.X, mn.Y, mn.Z),
            new Vector3(mn.X, mx.Y, mn.Z),
            new Vector3(mx.X, mx.Y, mn.Z),
            new Vector3(mn.X, mn.Y, mx.Z),
            new Vector3(mx.X, mn.Y, mx.Z),
            new Vector3(mn.X, mx.Y, mx.Z),
            new Vector3(mx.X, mx.Y, mx.Z),
        ];
    }

    public bool Equals(Aabb3D other) => Min.Equals(other.Min) && Max.Equals(other.Max);

    public override bool Equals(object? obj) => obj is Aabb3D other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Min, Max);

    public override string ToString() => $"Aabb3D(min={Min}, max={Max})";

    public static bool operator ==(Aabb3D left, Aabb3D right) => left.Equals(right);

    public static bool operator !=(Aabb3D left, Aabb3D right) => !left.Equals(right);

    private void RequireFiniteCorners(string name)
    {
        RuntimeReferenceGuards.RequireFinite(Min, $"{name}.{nameof(Min)}");
        RuntimeReferenceGuards.RequireFinite(Max, $"{name}.{nameof(Max)}");
    }
}
