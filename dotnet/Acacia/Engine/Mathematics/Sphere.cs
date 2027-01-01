using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>A solid sphere: every point within <see cref="Radius"/> of <see cref="Center"/>.</summary>
public readonly struct Sphere : IEquatable<Sphere>
{
    /// <summary>The center of the sphere.</summary>
    public Vector3 Center { get; }

    /// <summary>The radius of the sphere, never negative.</summary>
    public float Radius { get; }

    /// <summary>A sphere of <paramref name="radius"/> around <paramref name="center"/>.</summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A number is not finite, or <paramref name="radius"/> is negative.
    /// </exception>
    public Sphere(Vector3 center, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        Center = center;
        Radius = radius;
    }

    /// <summary>Whether <paramref name="point"/> lies inside the sphere or on its surface.</summary>
    public bool ContainsPoint(Vector3 point) => (point - Center).LengthSquared() <= Radius * Radius;

    /// <summary>
    /// The point of the solid sphere closest to <paramref name="point"/>: the point itself when inside.
    /// </summary>
    public Vector3 ClosestPoint(Vector3 point)
    {
        Vector3 offset = point - Center;
        float distance = offset.Length();
        return distance <= Radius ? point : Center + offset * (Radius / distance);
    }

    public bool Equals(Sphere other) => Center == other.Center && Radius == other.Radius;

    public override bool Equals(object? obj) => obj is Sphere other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Center, Radius);

    public override string ToString() => $"Sphere(Center={Center}, Radius={Radius})";

    public static bool operator ==(Sphere left, Sphere right) => left.Equals(right);

    public static bool operator !=(Sphere left, Sphere right) => !left.Equals(right);
}
