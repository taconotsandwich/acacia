using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// A 3D plane defined by <c>Normal · p - D = 0</c>.
///
/// The positive half-space (<see cref="SignedDistance"/> &gt; 0) lies on the side
/// <see cref="Normal"/> points into.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct Plane : IEquatable<Plane>
{
    /// <summary>Plane normal vector.</summary>
    public Vector3 Normal { get; }

    /// <summary>Plane offset such that <c>Vector3.Dot(Normal, p) - D == 0</c> on the plane.</summary>
    public float D { get; }

    /// <summary>Constructs a plane from an explicit normal and offset <c>d</c>.</summary>
    public Plane(Vector3 normal, float d)
    {
        RuntimeReferenceGuards.RequireFinite(normal, nameof(normal));
        RuntimeReferenceGuards.RequireFinite(d, nameof(d));
        Normal = normal;
        D = d;
    }

    /// <summary>
    /// Constructs a plane passing through <paramref name="point"/> with normal <paramref name="normal"/>.
    /// </summary>
    public static Plane FromNormalAndPoint(Vector3 normal, Vector3 point)
    {
        RuntimeReferenceGuards.RequireFinite(normal, nameof(normal));
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        return new(normal, Vector3.Dot(normal, point));
    }

    /// <summary>
    /// Returns this plane with a unit-length normal (when non-zero), scaling <see cref="D"/> to match.
    /// </summary>
    public Plane Normalized()
    {
        float length = Normal.Length();
        if (length > 0.0f)
            return new(Normal / length, D / length);
        return this;
    }

    /// <summary>
    /// Signed distance from <paramref name="point"/> to the plane along <see cref="Normal"/> (when normalized).
    /// </summary>
    public float SignedDistance(Vector3 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        return Vector3.Dot(Normal, point) - D;
    }

    public bool Equals(Plane other) => Normal.Equals(other.Normal) && D.Equals(other.D);

    public override bool Equals(object? obj) => obj is Plane other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Normal, D);

    public override string ToString() => $"Plane(normal={Normal}, d={D})";

    public static bool operator ==(Plane left, Plane right) => left.Equals(right);

    public static bool operator !=(Plane left, Plane right) => !left.Equals(right);
}
