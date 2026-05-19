using System.Numerics;

namespace Acacia.Engine;

/// <summary>An axis-aligned bounding box defined by center and extents.</summary>
public struct Bounds : IEquatable<Bounds>
{
    /// <summary>The center of the bounding box.</summary>
    public Vector3 Center;

    /// <summary>The half-size of the bounding box along each axis.</summary>
    public Vector3 Extents;

    public Bounds(Vector3 center, Vector3 size)
    {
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
        var min = Min;
        var max = Max;
        return point.X >= min.X && point.X <= max.X
            && point.Y >= min.Y && point.Y <= max.Y
            && point.Z >= min.Z && point.Z <= max.Z;
    }

    /// <summary>Returns true if this bounding box overlaps another.</summary>
    public bool Intersects(Bounds other)
    {
        var aMin = Min; var aMax = Max;
        var bMin = other.Min; var bMax = other.Max;
        return aMin.X <= bMax.X && aMax.X >= bMin.X
            && aMin.Y <= bMax.Y && aMax.Y >= bMin.Y
            && aMin.Z <= bMax.Z && aMax.Z >= bMin.Z;
    }

    /// <summary>Grows the bounds to include the given point.</summary>
    public void Encapsulate(Vector3 point)
    {
        var min = Vector3.Min(Min, point);
        var max = Vector3.Max(Max, point);
        Center = (min + max) * 0.5f;
        Extents = (max - min) * 0.5f;
    }

    /// <summary>Grows the bounds to include another bounding box.</summary>
    public void Encapsulate(Bounds other)
    {
        Encapsulate(other.Min);
        Encapsulate(other.Max);
    }

    /// <summary>Expands the bounds by the given amount in each direction.</summary>
    public void Expand(float amount) => Extents += new Vector3(amount * 0.5f);

    public bool Equals(Bounds other) => Center == other.Center && Extents == other.Extents;
    public override bool Equals(object? obj) => obj is Bounds b && Equals(b);
    public override int GetHashCode() => HashCode.Combine(Center, Extents);
    public override string ToString() => $"Bounds(Center={Center}, Extents={Extents})";

    public static bool operator ==(Bounds left, Bounds right) => left.Equals(right);
    public static bool operator !=(Bounds left, Bounds right) => !left.Equals(right);
}
