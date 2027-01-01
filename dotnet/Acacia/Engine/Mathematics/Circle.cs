using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>A solid circle: every point within <see cref="Radius"/> of <see cref="Center"/>.</summary>
public readonly struct Circle : IEquatable<Circle>
{
    /// <summary>The center of the circle.</summary>
    public Vector2 Center { get; }

    /// <summary>The radius of the circle, never negative.</summary>
    public float Radius { get; }

    /// <summary>A circle of <paramref name="radius"/> around <paramref name="center"/>.</summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A number is not finite, or <paramref name="radius"/> is negative.
    /// </exception>
    public Circle(Vector2 center, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        Center = center;
        Radius = radius;
    }

    /// <summary>Whether <paramref name="point"/> lies inside the circle or on its edge.</summary>
    public bool ContainsPoint(Vector2 point) => (point - Center).LengthSquared() <= Radius * Radius;

    /// <summary>
    /// The point of the solid circle closest to <paramref name="point"/>: the point itself when inside.
    /// </summary>
    public Vector2 ClosestPoint(Vector2 point)
    {
        Vector2 offset = point - Center;
        float distance = offset.Length();
        return distance <= Radius ? point : Center + offset * (Radius / distance);
    }

    public bool Equals(Circle other) => Center == other.Center && Radius == other.Radius;

    public override bool Equals(object? obj) => obj is Circle other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Center, Radius);

    public override string ToString() => $"Circle(Center={Center}, Radius={Radius})";

    public static bool operator ==(Circle left, Circle right) => left.Equals(right);

    public static bool operator !=(Circle left, Circle right) => !left.Equals(right);
}
