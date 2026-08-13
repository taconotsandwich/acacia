using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>An axis-aligned bounding box defined by center and extents.</summary>
public struct Bounds3D : IEquatable<Bounds3D>
{
    /// <summary>The center of the bounding box.</summary>
    public Vector3 Center;

    /// <summary>The half-size of the bounding box along each axis.</summary>
    public Vector3 Extents;

    public Bounds3D(Vector3 center, Vector3 size)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireFinite(size, nameof(size));
        if (size.X < 0f || size.Y < 0f || size.Z < 0f)
            throw new ArgumentOutOfRangeException(nameof(size), size, "Bounds size components must be non-negative.");

        Center = center;
        Extents = size * 0.5f;
    }

    /// <summary>The minimum corner of the bounding box.</summary>
    public Vector3 Min => Center - Extents;

    /// <summary>The maximum corner of the bounding box.</summary>
    public Vector3 Max => Center + Extents;

    /// <summary>The full size of the bounding box (2 * Extents).</summary>
    public Vector3 Size => Extents * 2f;

    /// <summary>Returns true if the point is inside the bounding box.</summary>
    public bool Contains(Vector3 point)
    {
        Validate(this, nameof(Bounds3D));
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        var min = Min;
        var max = Max;
        return point.X >= min.X && point.X <= max.X
            && point.Y >= min.Y && point.Y <= max.Y
            && point.Z >= min.Z && point.Z <= max.Z;
    }

    /// <summary>Returns true if this bounding box overlaps another.</summary>
    public bool Intersects(Bounds3D other)
    {
        Validate(this, nameof(Bounds3D));
        Validate(other, nameof(other));
        var aMin = Min; var aMax = Max;
        var bMin = other.Min; var bMax = other.Max;
        return aMin.X <= bMax.X && aMax.X >= bMin.X
            && aMin.Y <= bMax.Y && aMax.Y >= bMin.Y
            && aMin.Z <= bMax.Z && aMax.Z >= bMin.Z;
    }

    /// <summary>Grows the bounds to include the given point.</summary>
    public void Encapsulate(Vector3 point)
    {
        Validate(this, nameof(Bounds3D));
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        var min = Vector3.Min(Min, point);
        var max = Vector3.Max(Max, point);
        Center = (min + max) * 0.5f;
        Extents = (max - min) * 0.5f;
    }

    /// <summary>Grows the bounds to include another bounding box.</summary>
    public void Encapsulate(Bounds3D other)
    {
        Validate(other, nameof(other));
        Encapsulate(other.Min);
        Encapsulate(other.Max);
    }

    /// <summary>Expands the bounds by the given amount in each direction.</summary>
    public void Expand(float amount)
    {
        Validate(this, nameof(Bounds3D));
        RuntimeReferenceGuards.RequireFinite(amount, nameof(amount));
        var next = Extents + new Vector3(amount * 0.5f);
        if (next.X < 0f || next.Y < 0f || next.Z < 0f)
            throw new ArgumentOutOfRangeException(nameof(amount), amount, "Bounds expansion cannot make extents negative.");
        Extents = next;
    }

    public bool Equals(Bounds3D other) => Center == other.Center && Extents == other.Extents;
    public override bool Equals(object? obj) => obj is Bounds3D b && Equals(b);
    public override int GetHashCode() => HashCode.Combine(Center, Extents);
    public override string ToString() => $"Bounds3D(Center={Center}, Extents={Extents})";

    public static bool operator ==(Bounds3D left, Bounds3D right) => left.Equals(right);
    public static bool operator !=(Bounds3D left, Bounds3D right) => !left.Equals(right);

    private static void Validate(Bounds3D bounds, string name)
    {
        RuntimeReferenceGuards.RequireFinite(bounds.Center, $"{name}.{nameof(Center)}");
        RuntimeReferenceGuards.RequireFinite(bounds.Extents, $"{name}.{nameof(Extents)}");
        if (bounds.Extents.X < 0f || bounds.Extents.Y < 0f || bounds.Extents.Z < 0f)
            throw new ArgumentOutOfRangeException(name, bounds, $"{name} extents must be non-negative.");
    }
}
