#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

internal static class ZoneShapeValidation
{
    private static ZoneException InvalidShape(string message, string typeName, string field) =>
        new(ZoneErrorCode.InvalidShape, message, typeName: typeName, field: field);

    private static ZoneException InvalidTransform(string message, string typeName, string field) =>
        new(ZoneErrorCode.InvalidTransform, message, typeName: typeName, field: field);

    private static void RequirePositive(float value, string typeName, string field)
    {
        if (!float.IsFinite(value) || value <= 0f)
            throw InvalidShape($"{field} must be finite and greater than zero.", typeName, field);
    }

    private static void RequireNonNegative(float value, string typeName, string field)
    {
        if (!float.IsFinite(value) || value < 0f)
            throw InvalidShape($"{field} must be finite and not negative.", typeName, field);
    }

    private static bool IsFinite(Vector2 value) => float.IsFinite(value.X) && float.IsFinite(value.Y);

    private static bool IsFinite(Vector3 value) =>
        float.IsFinite(value.X) && float.IsFinite(value.Y) && float.IsFinite(value.Z);

    internal static void Validate2D(ZoneShape2D shape)
    {
        switch (shape)
        {
            case ZoneShape2D.Global:
                break;
            case ZoneShape2D.Rect rect:
                RequirePositive(rect.Size.X, nameof(ZoneShape2D), "size");
                RequirePositive(rect.Size.Y, nameof(ZoneShape2D), "size");
                break;
            case ZoneShape2D.Circle circle:
                RequirePositive(circle.Radius, nameof(ZoneShape2D), "radius");
                break;
            case ZoneShape2D.Capsule capsule:
                RequirePositive(capsule.Radius, nameof(ZoneShape2D), "radius");
                RequireNonNegative(capsule.HalfHeight, nameof(ZoneShape2D), "half_height");
                break;
            case ZoneShape2D.Polygon polygon:
                ValidatePolygon(polygon.PointSpan);
                break;
            default:
                throw InvalidShape("Unsupported 2D zone shape.", nameof(ZoneShape2D), "shape");
        }
    }

    internal static void Validate3D(ZoneShape3D shape)
    {
        switch (shape)
        {
            case ZoneShape3D.Global:
                break;
            case ZoneShape3D.Box box:
                RequirePositive(box.Size.X, nameof(ZoneShape3D), "size");
                RequirePositive(box.Size.Y, nameof(ZoneShape3D), "size");
                RequirePositive(box.Size.Z, nameof(ZoneShape3D), "size");
                break;
            case ZoneShape3D.Sphere sphere:
                RequirePositive(sphere.Radius, nameof(ZoneShape3D), "radius");
                break;
            case ZoneShape3D.Capsule capsule:
                RequirePositive(capsule.Radius, nameof(ZoneShape3D), "radius");
                RequireNonNegative(capsule.HalfHeight, nameof(ZoneShape3D), "half_height");
                break;
            case ZoneShape3D.Cylinder cylinder:
                RequirePositive(cylinder.Radius, nameof(ZoneShape3D), "radius");
                RequirePositive(cylinder.HalfHeight, nameof(ZoneShape3D), "half_height");
                break;
            case ZoneShape3D.ConvexHull hull:
                ValidateConvexHull(hull.PointSpan);
                break;
            default:
                throw InvalidShape("Unsupported 3D zone shape.", nameof(ZoneShape3D), "shape");
        }
    }

    internal static void ValidatePlacement2D(ZoneShape2D shape, Vector2 translation, float rotation, Vector2 scale)
    {
        if (shape is ZoneShape2D.Global)
            return;
        if (!IsFinite(translation))
        {
            throw InvalidTransform(
                "Translation must contain finite coordinates.",
                nameof(ZoneGeometry2D),
                "translation"
            );
        }
        if (!float.IsFinite(rotation))
            throw InvalidTransform("Rotation angle must be finite.", nameof(ZoneGeometry2D), "rotation");
        if (!IsFinite(scale))
            throw InvalidTransform("Scale must contain finite axes.", nameof(ZoneGeometry2D), "scale");

        switch (shape)
        {
            case ZoneShape2D.Rect or ZoneShape2D.Polygon:
                if (scale.X == 0f || scale.Y == 0f)
                {
                    throw InvalidTransform(
                        "Shape requires non-zero x and y scale axes.",
                        nameof(ZoneGeometry2D),
                        "scale"
                    );
                }
                break;
            case ZoneShape2D.Circle:
                if (MathF.Max(MathF.Abs(scale.X), MathF.Abs(scale.Y)) == 0f)
                {
                    throw InvalidTransform(
                        "Circle requires at least one non-zero scale axis.",
                        nameof(ZoneGeometry2D),
                        "scale"
                    );
                }
                break;
            case ZoneShape2D.Capsule capsule:
                if (scale.X == 0f || (capsule.HalfHeight > 0f && scale.Y == 0f))
                {
                    throw InvalidTransform(
                        "Capsule requires non-zero x scale and non-zero y scale for non-zero half-height.",
                        nameof(ZoneGeometry2D),
                        "scale"
                    );
                }
                break;
        }
    }

    internal static void ValidatePlacement3D(ZoneShape3D shape, Vector3 translation, Quaternion rotation, Vector3 scale)
    {
        if (shape is ZoneShape3D.Global)
            return;
        if (!IsFinite(translation))
        {
            throw InvalidTransform(
                "Translation must contain finite coordinates.",
                nameof(ZoneGeometry3D),
                "translation"
            );
        }
        float rotSq = rotation.LengthSquared();
        if (
            !float.IsFinite(rotation.X)
            || !float.IsFinite(rotation.Y)
            || !float.IsFinite(rotation.Z)
            || !float.IsFinite(rotation.W)
            || !float.IsFinite(rotSq)
            || rotSq <= 1e-24f
        )
        {
            throw InvalidTransform(
                "Rotation quaternion must be finite and non-zero.",
                nameof(ZoneGeometry3D),
                "rotation"
            );
        }
        if (!IsFinite(scale))
            throw InvalidTransform("Scale must contain finite axes.", nameof(ZoneGeometry3D), "scale");

        float radial = MathF.Max(MathF.Abs(scale.X), MathF.Abs(scale.Z));
        switch (shape)
        {
            case ZoneShape3D.Box or ZoneShape3D.ConvexHull:
                if (scale.X == 0f || scale.Y == 0f || scale.Z == 0f)
                {
                    throw InvalidTransform(
                        "Shape requires non-zero x, y, and z scale axes.",
                        nameof(ZoneGeometry3D),
                        "scale"
                    );
                }
                break;
            case ZoneShape3D.Sphere:
                if (MathF.Max(radial, MathF.Abs(scale.Y)) == 0f)
                {
                    throw InvalidTransform(
                        "Sphere requires at least one non-zero scale axis.",
                        nameof(ZoneGeometry3D),
                        "scale"
                    );
                }
                break;
            case ZoneShape3D.Capsule capsule:
                if (radial == 0f || (capsule.HalfHeight > 0f && scale.Y == 0f))
                {
                    throw InvalidTransform(
                        "Capsule requires non-zero horizontal scale and non-zero y scale for non-zero half-height.",
                        nameof(ZoneGeometry3D),
                        "scale"
                    );
                }
                break;
            case ZoneShape3D.Cylinder:
                if (radial == 0f || scale.Y == 0f)
                {
                    throw InvalidTransform(
                        "Cylinder requires non-zero horizontal scale and non-zero y scale.",
                        nameof(ZoneGeometry3D),
                        "scale"
                    );
                }
                break;
        }
    }

    private static void ValidatePolygon(ReadOnlySpan<Vector2> points)
    {
        int n = points.Length;
        if (n < 3)
            throw InvalidShape("Polygon requires at least 3 vertices.", nameof(ZoneShape2D), "points");
        Vector2 min = new(float.PositiveInfinity);
        Vector2 max = new(float.NegativeInfinity);
        for (int i = 0; i < n; i++)
        {
            if (!IsFinite(points[i]))
                throw InvalidShape("Polygon vertices must be finite.", nameof(ZoneShape2D), "points");
            min = Vector2.Min(min, points[i]);
            max = Vector2.Max(max, points[i]);
        }
        float diag = (max - min).Length();
        if (!float.IsFinite(diag) || diag <= 0f)
            throw InvalidShape("Polygon vertices cannot collapse to a single point.", nameof(ZoneShape2D), "points");

        float vertexEps = MathF.Max(diag * 1e-6f, 1e-6f);
        float vertexEpsSq = vertexEps * vertexEps;
        for (int i = 0; i < n; i++)
        for (int j = i + 1; j < n; j++)
            if ((points[i] - points[j]).LengthSquared() <= vertexEpsSq)
                throw InvalidShape("Polygon vertices must be distinct.", nameof(ZoneShape2D), "points");

        Vector2 origin = points[0];
        float areaTwice = 0f;
        for (int i = 0; i < n; i++)
        {
            Vector2 a = points[i] - origin;
            Vector2 b = points[(i + 1) % n] - origin;
            areaTwice += a.X * b.Y - a.Y * b.X;
        }
        float area = MathF.Abs(areaTwice * 0.5f);
        if (!float.IsFinite(area) || area <= MathF.Max(diag * diag * 1e-7f, 1e-12f))
            throw InvalidShape("Polygon vertices are collinear or enclose zero area.", nameof(ZoneShape2D), "points");

        float intersectEps = MathF.Max(diag * 1e-6f, 1e-7f);
        for (int i = 0; i < n; i++)
        {
            Vector2 a = points[i] - origin;
            Vector2 b = points[(i + 1) % n] - origin;
            for (int j = i + 1; j < n; j++)
            {
                Vector2 c = points[j] - origin;
                Vector2 d = points[(j + 1) % n] - origin;
                if (j == i + 1 || (i == 0 && j == n - 1))
                {
                    Vector2 e1 = j == i + 1 ? b - a : d - c;
                    Vector2 e2 = j == i + 1 ? d - c : b - a;
                    if (Vector2.Dot(Vector2.Normalize(e1), Vector2.Normalize(e2)) <= -1f + 1e-5f)
                    {
                        throw InvalidShape(
                            "Polygon contains overlapping backtracking edges.",
                            nameof(ZoneShape2D),
                            "points"
                        );
                    }
                    continue;
                }
                if (SegmentDistanceSq(a, b, c, d) <= intersectEps * intersectEps)
                    throw InvalidShape("Polygon edges must not self-intersect.", nameof(ZoneShape2D), "points");
            }
        }
    }

    private static float SegmentDistanceSq(Vector2 p1, Vector2 q1, Vector2 p2, Vector2 q2)
    {
        Vector2 d1 = q1 - p1;
        Vector2 d2 = q2 - p2;
        Vector2 r = p1 - p2;
        float a = Vector2.Dot(d1, d1);
        float e = Vector2.Dot(d2, d2);
        float f = Vector2.Dot(d2, r);
        float c = Vector2.Dot(d1, r);
        float b = Vector2.Dot(d1, d2);
        float denom = a * e - b * b;
        float s = denom != 0f ? Math.Clamp((b * f - c * e) / denom, 0f, 1f) : 0f;
        float t = (b * s + f) / e;
        if (t < 0f)
        {
            t = 0f;
            s = Math.Clamp(-c / a, 0f, 1f);
        }
        else if (t > 1f)
        {
            t = 1f;
            s = Math.Clamp((b - c) / a, 0f, 1f);
        }
        Vector2 c1 = p1 + d1 * s;
        Vector2 c2 = p2 + d2 * t;
        return (c1 - c2).LengthSquared();
    }

    private static void ValidateConvexHull(ReadOnlySpan<Vector3> points)
    {
        if (points.Length < 4)
            throw InvalidShape("Convex hull requires at least 4 points.", nameof(ZoneShape3D), "points");
        Vector3 min = new(float.PositiveInfinity);
        Vector3 max = new(float.NegativeInfinity);
        foreach (Vector3 p in points)
        {
            if (!IsFinite(p))
                throw InvalidShape("Convex hull points must be finite.", nameof(ZoneShape3D), "points");
            min = Vector3.Min(min, p);
            max = Vector3.Max(max, p);
        }
        float diag = (max - min).Length();
        if (!float.IsFinite(diag) || diag <= 0f)
            throw InvalidShape("Convex hull points cannot collapse to a single point.", nameof(ZoneShape3D), "points");

        Vector3 p0 = points[0];
        Vector3 p1 = p0;
        float bestDistSq = -1f;
        foreach (Vector3 p in points)
        {
            float d = (p - p0).LengthSquared();
            if (d > bestDistSq)
            {
                bestDistSq = d;
                p1 = p;
            }
        }
        float len01 = MathF.Sqrt(bestDistSq);
        if (len01 <= MathF.Max(diag * 1e-6f, 1e-6f))
            throw InvalidShape("Convex hull points are coincident.", nameof(ZoneShape3D), "points");

        Vector3 edge01 = p1 - p0;
        Vector3 bestCross = Vector3.Zero;
        float bestAreaSq = -1f;
        foreach (Vector3 p in points)
        {
            Vector3 cross = Vector3.Cross(edge01, p - p0);
            float areaSq = cross.LengthSquared();
            if (areaSq > bestAreaSq)
            {
                bestAreaSq = areaSq;
                bestCross = cross;
            }
        }
        float area2 = MathF.Sqrt(bestAreaSq);
        if (!float.IsFinite(area2) || area2 <= len01 * MathF.Max(diag * 1e-6f, 1e-6f))
            throw InvalidShape("Convex hull points are collinear.", nameof(ZoneShape3D), "points");

        Vector3 normal = bestCross / area2;
        float maxHeight = 0f;
        foreach (Vector3 p in points)
            maxHeight = MathF.Max(maxHeight, MathF.Abs(Vector3.Dot(p - p0, normal)));
        if (!float.IsFinite(maxHeight) || maxHeight <= MathF.Max(diag * 1e-5f, 1e-6f))
        {
            throw InvalidShape(
                "Convex hull points are coplanar and enclose zero volume.",
                nameof(ZoneShape3D),
                "points"
            );
        }
    }
}
