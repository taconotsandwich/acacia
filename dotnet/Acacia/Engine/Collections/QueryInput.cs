using System.Numerics;

namespace Acacia.Engine.Collections;

/// <summary>
/// Checks the input of a spatial container query before it reaches native code and converts it to
/// the native form, so every container refuses the same bad input with the same exception.
/// </summary>
internal static class QueryInput
{
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="point"/> is not finite.</exception>
    internal static Vec3 Point(Vector3 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        return point.AsFfi();
    }

    /// <exception cref="ArgumentOutOfRangeException"><paramref name="point"/> is not finite.</exception>
    internal static Vec2 Point(Vector2 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        return point.AsFfi();
    }

    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="center"/> is not finite, or <paramref name="radius"/> is negative or not finite.
    /// </exception>
    internal static (Vec3 Center, float Radius) Sphere(Vector3 center, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        return (center.AsFfi(), RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius)));
    }

    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="center"/> is not finite, or <paramref name="radius"/> is negative or not finite.
    /// </exception>
    internal static (Vec2 Center, float Radius) Circle(Vector2 center, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        return (center.AsFfi(), RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius)));
    }

    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="origin"/> is not finite, <paramref name="direction"/> is zero or not finite, or
    /// <paramref name="maxDistance"/> is not finite and positive.
    /// </exception>
    internal static (Vec3 Origin, Vec3 Direction, float MaxDistance) Ray(
        Vector3 origin,
        Vector3 direction,
        float maxDistance
    )
    {
        RuntimeReferenceGuards.RequireFinite(origin, nameof(origin));
        RuntimeReferenceGuards.RequireNonZero(direction, nameof(direction));
        maxDistance = RuntimeReferenceGuards.RequirePositive(maxDistance, nameof(maxDistance));
        return (origin.AsFfi(), direction.AsFfi(), maxDistance);
    }

    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="origin"/> is not finite, <paramref name="direction"/> is zero or not finite, or
    /// <paramref name="maxDistance"/> is not finite and positive.
    /// </exception>
    internal static (Vec2 Origin, Vec2 Direction, float MaxDistance) Ray(
        Vector2 origin,
        Vector2 direction,
        float maxDistance
    )
    {
        RuntimeReferenceGuards.RequireFinite(origin, nameof(origin));
        RuntimeReferenceGuards.RequireNonZero(direction, nameof(direction));
        maxDistance = RuntimeReferenceGuards.RequirePositive(maxDistance, nameof(maxDistance));
        return (origin.AsFfi(), direction.AsFfi(), maxDistance);
    }
}
