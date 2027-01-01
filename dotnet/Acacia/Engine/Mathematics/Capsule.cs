using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// A solid capsule: every point within <see cref="Radius"/> of the segment from <see cref="Start"/>
/// to <see cref="End"/>.
/// </summary>
public readonly struct Capsule : IEquatable<Capsule>
{
    /// <summary>One end of the capsule's axis.</summary>
    public Vector3 Start { get; }

    /// <summary>The other end of the capsule's axis.</summary>
    public Vector3 End { get; }

    /// <summary>The radius around the axis, never negative.</summary>
    public float Radius { get; }

    /// <summary>
    /// A capsule of <paramref name="radius"/> around the segment from <paramref name="start"/> to
    /// <paramref name="end"/>.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A number is not finite, or <paramref name="radius"/> is negative.
    /// </exception>
    public Capsule(Vector3 start, Vector3 end, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(start, nameof(start));
        RuntimeReferenceGuards.RequireFinite(end, nameof(end));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        Start = start;
        End = end;
        Radius = radius;
    }

    /// <summary>Whether <paramref name="point"/> lies inside the capsule or on its surface.</summary>
    public bool ContainsPoint(Vector3 point)
    {
        Vector3 axis = Geometry3D.ClosestPointOnSegment(Start, End, point);
        return (point - axis).LengthSquared() <= Radius * Radius;
    }

    /// <summary>
    /// The point of the solid capsule closest to <paramref name="point"/>: the point itself when inside.
    /// </summary>
    public Vector3 ClosestPoint(Vector3 point)
    {
        Vector3 axis = Geometry3D.ClosestPointOnSegment(Start, End, point);
        Vector3 offset = point - axis;
        float distance = offset.Length();
        return distance <= Radius ? point : axis + offset * (Radius / distance);
    }

    public bool Equals(Capsule other) => Start == other.Start && End == other.End && Radius == other.Radius;

    public override bool Equals(object? obj) => obj is Capsule other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Start, End, Radius);

    public override string ToString() => $"Capsule(Start={Start}, End={End}, Radius={Radius})";

    public static bool operator ==(Capsule left, Capsule right) => left.Equals(right);

    public static bool operator !=(Capsule left, Capsule right) => !left.Equals(right);
}
