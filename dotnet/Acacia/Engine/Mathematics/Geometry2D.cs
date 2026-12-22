using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// 2D geometry: closest points on segments and polygon operations. A polygon is its vertices in
/// order, closed from the last back to the first; counterclockwise is the positive winding.
/// </summary>
public static class Geometry2D
{
    /// <summary>
    /// The point of the segment from <paramref name="start"/> to <paramref name="end"/> closest to
    /// <paramref name="point"/>.
    /// </summary>
    public static Vector2 ClosestPointOnSegment(Vector2 start, Vector2 end, Vector2 point)
    {
        Vector2 edge = end - start;
        float lengthSquared = edge.LengthSquared();
        if (lengthSquared <= 0f)
            return start;
        return start + edge * Math.Clamp(Vector2.Dot(point - start, edge) / lengthSquared, 0f, 1f);
    }

    /// <summary>The shoelace area of <paramref name="polygon"/>: positive when it winds counterclockwise.</summary>
    public static float PolygonSignedArea(ReadOnlySpan<Vector2> polygon)
    {
        if (polygon.IsEmpty)
            return 0f;
        Vector2 previous = polygon[^1];
        float twice = 0f;
        foreach (Vector2 point in polygon)
        {
            twice += PerpDot(previous, point);
            previous = point;
        }

        return twice * 0.5f;
    }

    /// <summary>Whether <paramref name="polygon"/> winds clockwise: its signed area is negative.</summary>
    public static bool IsPolygonClockwise(ReadOnlySpan<Vector2> polygon) => PolygonSignedArea(polygon) < 0f;

    /// <summary>
    /// Whether <paramref name="point"/> lies inside <paramref name="polygon"/> by the even-odd rule,
    /// which also holds for self-intersecting outlines. Points on an edge may fall either way.
    /// </summary>
    public static bool PolygonContainsPoint(ReadOnlySpan<Vector2> polygon, Vector2 point)
    {
        if (polygon.IsEmpty)
            return false;
        Vector2 previous = polygon[^1];
        bool inside = false;
        foreach (Vector2 current in polygon)
        {
            if (current.Y > point.Y != previous.Y > point.Y)
            {
                float slope = (previous.X - current.X) / (previous.Y - current.Y);
                float crossing = current.X + (point.Y - current.Y) * slope;
                if (point.X < crossing)
                    inside = !inside;
            }

            previous = current;
        }

        return inside;
    }

    /// <summary>
    /// The convex hull of <paramref name="points"/>, counterclockwise from the lowest-X (then lowest-Y)
    /// point, without collinear points. Fewer than three distinct points come back as they are,
    /// deduplicated and sorted.
    /// </summary>
    public static Vector2[] ConvexHull(ReadOnlySpan<Vector2> points)
    {
        Vector2[] sorted = points.ToArray();
        Array.Sort(sorted, static (a, b) => a.X != b.X ? a.X.CompareTo(b.X) : a.Y.CompareTo(b.Y));
        int distinct = 0;
        foreach (Vector2 point in sorted)
        {
            if (distinct == 0 || sorted[distinct - 1] != point)
                sorted[distinct++] = point;
        }

        if (distinct < 3)
            return sorted[..distinct];

        // Andrew's monotone chain: the lower chain left to right, then the upper chain right to
        // left, never popping into the lower one.
        var hull = new List<Vector2>(distinct + 1);
        for (int i = 0; i < distinct; i++)
        {
            while (hull.Count >= 2 && !TurnsLeft(hull, sorted[i]))
                hull.RemoveAt(hull.Count - 1);
            hull.Add(sorted[i]);
        }

        int lowerCount = hull.Count + 1;
        for (int i = distinct - 2; i >= 0; i--)
        {
            while (hull.Count >= lowerCount && !TurnsLeft(hull, sorted[i]))
                hull.RemoveAt(hull.Count - 1);
            hull.Add(sorted[i]);
        }

        hull.RemoveAt(hull.Count - 1);
        return hull.ToArray();
    }

    private static bool TurnsLeft(List<Vector2> hull, Vector2 point)
    {
        Vector2 a = hull[^2];
        Vector2 b = hull[^1];
        return PerpDot(b - a, point - a) > 0f;
    }

    private static float PerpDot(Vector2 a, Vector2 b) => a.X * b.Y - a.Y * b.X;
}
