using System.Collections.Generic;
using System.Numerics;

namespace Acacia.Engine.Cinemachine;

/// <summary>
/// Spline helpers used by camera paths. Provides a uniform (centripetal weight
/// omitted) Catmull-Rom segment evaluator and a whole-path evaluator that maps a
/// normalized parameter onto a poly-line of control points. This backs FreeLook
/// rigs today and the Dolly track later.
/// </summary>
public static class SplineMath
{
    /// <summary>
    /// Evaluates a uniform Catmull-Rom segment. The curve passes through
    /// <paramref name="p1"/> at <paramref name="t"/> = 0 and through
    /// <paramref name="p2"/> at <paramref name="t"/> = 1, using
    /// <paramref name="p0"/> and <paramref name="p3"/> as the neighbouring
    /// control points that shape the incoming and outgoing tangents.
    /// </summary>
    public static Vector3 CatmullRom(in Vector3 p0, in Vector3 p1, in Vector3 p2, in Vector3 p3, float t)
    {
        float t2 = t * t;
        float t3 = t2 * t;

        // Standard uniform Catmull-Rom basis (tension 0.5).
        return 0.5f * (
            (2f * p1) +
            (-p0 + p2) * t +
            (2f * p0 - 5f * p1 + 4f * p2 - p3) * t2 +
            (-p0 + 3f * p1 - 3f * p2 + p3) * t3);
    }

    /// <summary>
    /// Evaluates a Catmull-Rom path through <paramref name="points"/> at the
    /// normalized parameter <paramref name="u"/> in [0, 1], where 0 is the first
    /// point and 1 is the last. Degenerate inputs are handled gracefully: an
    /// empty list returns <see cref="Vector3.Zero"/>, a single point returns that
    /// point, and <paramref name="u"/> is clamped to the path range. Endpoint
    /// tangents are produced by duplicating the terminal control points.
    /// </summary>
    public static Vector3 EvaluatePath(IReadOnlyList<Vector3> points, float u)
    {
        if (points == null || points.Count == 0) return Vector3.Zero;
        if (points.Count == 1) return points[0];

        int segmentCount = points.Count - 1;
        u = Math.Clamp(u, 0f, 1f);

        // Map the global parameter onto a segment index plus a local [0, 1] t.
        float scaled = u * segmentCount;
        int segment = (int)MathF.Floor(scaled);
        if (segment >= segmentCount) segment = segmentCount - 1;
        float localT = scaled - segment;

        Vector3 p1 = points[segment];
        Vector3 p2 = points[segment + 1];
        // Clamp neighbour indices so the ends reuse their terminal points.
        Vector3 p0 = points[segment > 0 ? segment - 1 : segment];
        Vector3 p3 = points[segment + 2 < points.Count ? segment + 2 : segment + 1];

        return CatmullRom(p0, p1, p2, p3, localT);
    }
}
