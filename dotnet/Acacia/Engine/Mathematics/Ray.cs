using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// A ray: a half-line from <see cref="Origin"/> along <see cref="Direction"/>, which has length 1, so a
/// distance along it is in the units of the scene.
/// </summary>
public readonly struct Ray : IEquatable<Ray>
{
    // The gap between 1 and the next float, Rust's f32::EPSILON; float.Epsilon is the smallest
    // subnormal instead.
    private const float SingleEpsilon = 1.1920929E-07f;

    /// <summary>Where the ray starts.</summary>
    public Vector3 Origin { get; }

    /// <summary>Where the ray points, with length 1.</summary>
    public Vector3 Direction { get; }

    /// <summary>
    /// The ray from <paramref name="origin"/> along <paramref name="direction"/>, which is normalized.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A number is not finite, or <paramref name="direction"/> is zero.
    /// </exception>
    public Ray(Vector3 origin, Vector3 direction)
    {
        RuntimeReferenceGuards.RequireFinite(origin, nameof(origin));
        RuntimeReferenceGuards.RequireFinite(direction, nameof(direction));
        // Scaled by its largest component first, a direction of any size has a length that
        // neither overflows nor vanishes.
        float largest = MathF.Max(MathF.Abs(direction.X), MathF.Max(MathF.Abs(direction.Y), MathF.Abs(direction.Z)));
        if (largest == 0f)
            throw new ArgumentOutOfRangeException(nameof(direction), direction, "direction must not be zero.");
        Origin = origin;
        Direction = Vector3.Normalize(direction / largest);
    }

    /// <summary>Returns the point at the given distance along the ray.</summary>
    public Vector3 GetPoint(float distance) => Origin + Direction * distance;

    /// <summary>The point of the ray closest to <paramref name="point"/>.</summary>
    public Vector3 ClosestPoint(Vector3 point) =>
        GetPoint(MathF.Max(Vector3.Dot(point - Origin, Direction), 0f));

    /// <summary>
    /// The distance along the ray at which it enters
    /// <paramref name="aabb"/>; 0 when the origin is inside. False when it misses.
    /// </summary>
    public bool TryIntersectAabb(Aabb3D aabb, out float distance) =>
        SlabEntry(
            [Origin.X, Origin.Y, Origin.Z],
            [Direction.X, Direction.Y, Direction.Z],
            [aabb.Min.X, aabb.Min.Y, aabb.Min.Z],
            [aabb.Max.X, aabb.Max.Y, aabb.Max.Z],
            out distance
        );

    /// <summary>
    /// The distance along the ray at which it enters
    /// <paramref name="orientedBox"/>; 0 when the origin is inside. False when it misses.
    /// </summary>
    public bool TryIntersectOrientedBox(OrientedBox orientedBox, out float distance)
    {
        Vector3 origin = orientedBox.ToLocal(Origin);
        Vector3 direction = Vector3.Transform(Direction, Quaternion.Conjugate(orientedBox.Rotation));
        Vector3 half = orientedBox.HalfExtents;
        return SlabEntry(
            [origin.X, origin.Y, origin.Z],
            [direction.X, direction.Y, direction.Z],
            [-half.X, -half.Y, -half.Z],
            [half.X, half.Y, half.Z],
            out distance
        );
    }

    /// <summary>
    /// The distance along the ray at which it crosses
    /// <paramref name="plane"/>, from either side. False when it runs parallel to the plane or the
    /// plane lies behind its origin.
    /// </summary>
    public bool TryIntersectPlane(System.Numerics.Plane plane, out float distance)
    {
        distance = 0f;
        float approach = Vector3.Dot(plane.Normal, Direction);
        if (approach == 0f)
            return false;
        float along = -System.Numerics.Plane.DotCoordinate(plane, Origin) / approach;
        if (!(along >= 0f && float.IsFinite(along)))
            return false;
        distance = along;
        return true;
    }

    /// <summary>
    /// The distance along the ray at which it enters
    /// <paramref name="sphere"/>; 0 when the origin is inside. False when it misses.
    /// </summary>
    public bool TryIntersectSphere(Sphere sphere, out float distance)
    {
        Vector3 offset = Origin - sphere.Center;
        return RoundEntry(
            Vector3.Dot(offset, Direction),
            offset.LengthSquared() - sphere.Radius * sphere.Radius,
            out distance
        );
    }

    /// <summary>
    /// The distance along the ray at which it hits
    /// <paramref name="triangle"/> from either side. False when it misses or runs parallel to the
    /// triangle's plane.
    /// </summary>
    public bool TryIntersectTriangle(Triangle triangle, out float distance)
    {
        // Moller-Trumbore: solve origin + t * direction = a + u * ab + v * ac.
        distance = 0f;
        Vector3 ab = triangle.B - triangle.A;
        Vector3 ac = triangle.C - triangle.A;
        Vector3 across = Vector3.Cross(Direction, ac);
        float determinant = Vector3.Dot(ab, across);
        float parallel = SingleEpsilon * Vector3.Cross(ab, ac).Length();
        if (MathF.Abs(determinant) <= parallel)
            return false;
        float inverse = 1f / determinant;
        Vector3 fromA = Origin - triangle.A;
        float u = Vector3.Dot(fromA, across) * inverse;
        if (u < 0f || u > 1f)
            return false;
        Vector3 up = Vector3.Cross(fromA, ab);
        float v = Vector3.Dot(Direction, up) * inverse;
        if (v < 0f || u + v > 1f)
            return false;
        float along = Vector3.Dot(ac, up) * inverse;
        if (!(along >= 0f))
            return false;
        distance = along;
        return true;
    }

    /// <summary>
    /// The slab-method entry of the ray <c>origin + t * direction</c> into the box from
    /// <paramref name="min"/> to <paramref name="max"/>: the smallest <c>t &gt;= 0</c> inside it.
    /// </summary>
    internal static bool SlabEntry(
        ReadOnlySpan<float> origin,
        ReadOnlySpan<float> direction,
        ReadOnlySpan<float> min,
        ReadOnlySpan<float> max,
        out float distance
    )
    {
        distance = 0f;
        float entry = 0f;
        float exit = float.PositiveInfinity;
        for (int axis = 0; axis < origin.Length; axis++)
        {
            float start = origin[axis];
            float step = direction[axis];
            if (step == 0f)
            {
                if (start < min[axis] || start > max[axis])
                    return false;
                continue;
            }

            float near = (min[axis] - start) / step;
            float far = (max[axis] - start) / step;
            entry = MathF.Max(entry, MathF.Min(near, far));
            exit = MathF.Min(exit, MathF.Max(near, far));
            if (entry > exit)
                return false;
        }

        distance = entry;
        return true;
    }

    /// <summary>
    /// The entry of a ray into a sphere or circle, from the dot of the origin's offset from the
    /// center with the direction (<paramref name="along"/>) and the offset's squared length less the
    /// squared radius (<paramref name="outside"/>): 0 when the origin is inside.
    /// </summary>
    internal static bool RoundEntry(float along, float outside, out float distance)
    {
        distance = 0f;
        if (outside <= 0f)
            return true;
        float discriminant = along * along - outside;
        if (along >= 0f || discriminant < 0f)
            return false;
        distance = -along - MathF.Sqrt(discriminant);
        return true;
    }

    public bool Equals(Ray other) => Origin == other.Origin && Direction == other.Direction;

    public override bool Equals(object? obj) => obj is Ray r && Equals(r);

    public override int GetHashCode() => HashCode.Combine(Origin, Direction);

    public override string ToString() => $"Ray(Origin={Origin}, Direction={Direction})";

    public static bool operator ==(Ray left, Ray right) => left.Equals(right);

    public static bool operator !=(Ray left, Ray right) => !left.Equals(right);
}
