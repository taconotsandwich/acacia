using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>3D geometry: closest points on segments.</summary>
public static class Geometry3D
{
    /// <summary>
    /// The point of the segment from <paramref name="start"/> to <paramref name="end"/> closest to
    /// <paramref name="point"/>.
    /// </summary>
    public static Vector3 ClosestPointOnSegment(Vector3 start, Vector3 end, Vector3 point)
    {
        Vector3 edge = end - start;
        float lengthSquared = edge.LengthSquared();
        if (lengthSquared <= 0f)
            return start;
        return start + edge * Math.Clamp(Vector3.Dot(point - start, edge) / lengthSquared, 0f, 1f);
    }

    /// <summary>
    /// The closest pair of points between the segment from <paramref name="firstStart"/> to
    /// <paramref name="firstEnd"/> and the one from <paramref name="secondStart"/> to
    /// <paramref name="secondEnd"/>. For parallel segments the pair is one of the closest.
    /// </summary>
    public static (Vector3 First, Vector3 Second) ClosestPointsBetweenSegments(
        Vector3 firstStart,
        Vector3 firstEnd,
        Vector3 secondStart,
        Vector3 secondEnd
    )
    {
        Vector3 first = firstEnd - firstStart;
        Vector3 second = secondEnd - secondStart;
        Vector3 offset = firstStart - secondStart;
        float firstSquared = first.LengthSquared();
        float secondSquared = second.LengthSquared();
        float secondOffset = Vector3.Dot(second, offset);
        if (firstSquared <= 0f && secondSquared <= 0f)
            return (firstStart, secondStart);
        float s;
        float t;
        if (firstSquared <= 0f)
        {
            s = 0f;
            t = Math.Clamp(secondOffset / secondSquared, 0f, 1f);
        }
        else
        {
            float firstOffset = Vector3.Dot(first, offset);
            if (secondSquared <= 0f)
            {
                s = Math.Clamp(-firstOffset / firstSquared, 0f, 1f);
                t = 0f;
            }
            else
            {
                float cross = Vector3.Dot(first, second);
                float denominator = firstSquared * secondSquared - cross * cross;
                s =
                    denominator > 0f
                        ? Math.Clamp((cross * secondOffset - firstOffset * secondSquared) / denominator, 0f, 1f)
                        : 0f;
                t = (cross * s + secondOffset) / secondSquared;
                if (t < 0f)
                {
                    t = 0f;
                    s = Math.Clamp(-firstOffset / firstSquared, 0f, 1f);
                }
                else if (t > 1f)
                {
                    t = 1f;
                    s = Math.Clamp((cross - firstOffset) / firstSquared, 0f, 1f);
                }
            }
        }

        return (firstStart + first * s, secondStart + second * t);
    }
}
