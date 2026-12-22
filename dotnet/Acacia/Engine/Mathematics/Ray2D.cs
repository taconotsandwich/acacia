using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>A 2D ray defined by an origin point and a direction.</summary>
public readonly struct Ray2D : IEquatable<Ray2D>
{
    /// <summary>The starting point of the ray.</summary>
    public readonly Vector2 Origin;

    /// <summary>The direction of the ray.</summary>
    public readonly Vector2 Direction;

    public Ray2D(Vector2 origin, Vector2 direction)
    {
        Origin = origin;
        Direction = direction;
    }

    /// <summary>Returns the point at the given distance along the ray.</summary>
    public Vector2 GetPoint(float distance) => Origin + Direction * distance;

    /// <summary>The point of the ray closest to <paramref name="point"/>.</summary>
    public Vector2 ClosestPoint(Vector2 point)
    {
        float lengthSquared = Direction.LengthSquared();
        if (lengthSquared <= 0f)
            return Origin;
        return GetPoint(MathF.Max(Vector2.Dot(point - Origin, Direction) / lengthSquared, 0f));
    }

    /// <summary>
    /// The distance along the ray, in multiples of <see cref="Direction"/>, at which it enters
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
    /// The distance along the ray, in multiples of <see cref="Direction"/>, at which it enters
    /// <paramref name="circle"/>; 0 when the origin is inside. False when it misses.
    /// </summary>
    public bool TryIntersectCircle(Circle circle, out float distance)
    {
        Vector2 offset = Origin - circle.Center;
        return Ray.RoundEntry(
            Vector2.Dot(offset, Direction),
            offset.LengthSquared() - circle.Radius * circle.Radius,
            Direction.LengthSquared(),
            out distance
        );
    }

    /// <summary>
    /// The distance along the ray, in multiples of <see cref="Direction"/>, at which it crosses the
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
