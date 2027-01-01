using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// A 2D ray: a half-line from <see cref="Origin"/> along <see cref="Direction"/>, which has length 1, so a
/// distance along it is in the units of the scene.
/// </summary>
public readonly struct Ray2D : IEquatable<Ray2D>
{
    /// <summary>Where the ray starts.</summary>
    public Vector2 Origin { get; }

    /// <summary>Where the ray points, with length 1.</summary>
    public Vector2 Direction { get; }

    /// <summary>
    /// The ray from <paramref name="origin"/> along <paramref name="direction"/>, which is normalized.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A number is not finite, or <paramref name="direction"/> is zero.
    /// </exception>
    public Ray2D(Vector2 origin, Vector2 direction)
    {
        RuntimeReferenceGuards.RequireFinite(origin, nameof(origin));
        RuntimeReferenceGuards.RequireFinite(direction, nameof(direction));
        // Scaled by its largest component first, a direction of any size has a length that
        // neither overflows nor vanishes.
        float largest = MathF.Max(MathF.Abs(direction.X), MathF.Abs(direction.Y));
        if (largest == 0f)
            throw new ArgumentOutOfRangeException(nameof(direction), direction, "direction must not be zero.");
        Origin = origin;
        Direction = Vector2.Normalize(direction / largest);
    }

    /// <summary>Returns the point at the given distance along the ray.</summary>
    public Vector2 GetPoint(float distance) => Origin + Direction * distance;

    /// <summary>The point of the ray closest to <paramref name="point"/>.</summary>
    public Vector2 ClosestPoint(Vector2 point) =>
        GetPoint(MathF.Max(Vector2.Dot(point - Origin, Direction), 0f));

    /// <summary>
    /// The distance along the ray at which it enters
    /// <paramref name="rect"/>; 0 when the origin is inside. False when it misses.
    /// </summary>
    public bool TryIntersectRect(Rect rect, out float distance) =>
        Ray.SlabEntry(
            [Origin.X, Origin.Y],
            [Direction.X, Direction.Y],
            [rect.X, rect.Y],
            [rect.X + rect.Width, rect.Y + rect.Height],
            out distance
        );

    /// <summary>
    /// The distance along the ray at which it enters
    /// <paramref name="circle"/>; 0 when the origin is inside. False when it misses.
    /// </summary>
    public bool TryIntersectCircle(Circle circle, out float distance)
    {
        Vector2 offset = Origin - circle.Center;
        return Ray.RoundEntry(
            Vector2.Dot(offset, Direction),
            offset.LengthSquared() - circle.Radius * circle.Radius,
            out distance
        );
    }

    /// <summary>
    /// The distance along the ray at which it crosses the
    /// segment from <paramref name="start"/> to <paramref name="end"/>. False when it misses or runs
    /// parallel to the segment.
    /// </summary>
    public bool TryIntersectSegment(Vector2 start, Vector2 end, out float distance)
    {
        distance = 0f;
        Vector2 edge = end - start;
        float denominator = PerpDot(Direction, edge);
        if (denominator == 0f)
            return false;
        Vector2 offset = start - Origin;
        float along = PerpDot(offset, edge) / denominator;
        float alongEdge = PerpDot(offset, Direction) / denominator;
        if (!(along >= 0f && alongEdge >= 0f && alongEdge <= 1f))
            return false;
        distance = along;
        return true;
    }

    private static float PerpDot(Vector2 a, Vector2 b) => a.X * b.Y - a.Y * b.X;

    public bool Equals(Ray2D other) => Origin == other.Origin && Direction == other.Direction;

    public override bool Equals(object? obj) => obj is Ray2D r && Equals(r);

    public override int GetHashCode() => HashCode.Combine(Origin, Direction);

    public override string ToString() => $"Ray2D(Origin={Origin}, Direction={Direction})";

    public static bool operator ==(Ray2D left, Ray2D right) => left.Equals(right);

    public static bool operator !=(Ray2D left, Ray2D right) => !left.Equals(right);
}
