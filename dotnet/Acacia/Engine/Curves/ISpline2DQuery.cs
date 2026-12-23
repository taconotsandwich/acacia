#nullable enable
using System.Numerics;

namespace Acacia.Engine.Curves;

/// <summary>
/// Answers what <see cref="Spline2D"/> asks the native spline, for a host that cannot
/// reach the runtime's exports; each member matches the native call it stands in for.
/// </summary>
internal interface ISpline2DQuery
{
    /// <summary>Throws <see cref="ArgumentException"/> when a point is not finite or there are too many.</summary>
    void Validate(IReadOnlyList<SplinePoint2D> points);

    float Length(IReadOnlyList<SplinePoint2D> points, bool closed);

    (Vector2 Position, Vector2 Tangent, float Rotation) Sample(
        IReadOnlyList<SplinePoint2D> points,
        bool closed,
        float at,
        bool byDistance
    );

    bool TryClosestPoint(
        IReadOnlyList<SplinePoint2D> points,
        bool closed,
        Vector2 position,
        out SplineNearest2D nearest
    );

    /// <summary>The split spline's points, or none when it cannot split.</summary>
    SplinePoint2D[] Split(IReadOnlyList<SplinePoint2D> points, bool closed, float fraction);
}
