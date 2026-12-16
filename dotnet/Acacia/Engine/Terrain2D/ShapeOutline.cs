using System.Numerics;

namespace Acacia.Engine.Terrain2D;

public static class ShapeOutline
{
    internal static readonly AsyncLocal<IShapeOutlineQuery?> Query = new();

    public static unsafe void Compute(
        ReadOnlySpan<ShapePoint> points,
        bool openEnded,
        int detail,
        List<Vector2> results
    )
    {
        ArgumentNullException.ThrowIfNull(results);
        var native = ShapePoint.ToNative(points);
        if (Query.Value is { } query)
        {
            var computed = query.Compute(points, openEnded, detail);
            results.Clear();
            results.AddRange(computed);
            return;
        }
        fixed (FfiShapePoint* pointer = native)
        {
            int count = RequireCount(
                NativeMethods.acacia_shape_outline_compute((nint)pointer, native.Length, Flag(openEnded), detail, 0, 0)
            );
            var outline = new Vector2[count];
            fixed (Vector2* output = outline)
            {
                int written = RequireCount(
                    NativeMethods.acacia_shape_outline_compute(
                        (nint)pointer,
                        native.Length,
                        Flag(openEnded),
                        detail,
                        (nint)output,
                        count
                    )
                );
                results.Clear();
                for (int index = 0; index < written; index++)
                    results.Add(outline[index]);
            }
        }
    }

    public static unsafe Vector2 Evaluate(ReadOnlySpan<ShapePoint> points, bool openEnded, int segment, float t)
    {
        int count = points.Length < (openEnded ? 2 : 3) ? 0 : points.Length - (openEnded ? 1 : 0);
        if (segment < 0 || segment >= count)
            throw new ArgumentOutOfRangeException(nameof(segment));
        if (!float.IsFinite(t))
            throw new ArgumentOutOfRangeException(nameof(t));
        var native = ShapePoint.ToNative(points);
        if (Query.Value is { } query)
            return query.Evaluate(points, openEnded, segment, t);
        Vector2 result = default;
        fixed (FfiShapePoint* pointer = native)
            Check(
                NativeMethods.acacia_shape_outline_evaluate(
                    (nint)pointer,
                    native.Length,
                    Flag(openEnded),
                    segment,
                    t,
                    (nint)(&result)
                )
            );
        return result;
    }

    public static unsafe bool FindNearest(
        ReadOnlySpan<ShapePoint> points,
        bool openEnded,
        int detail,
        Vector2 position,
        out int segment,
        out float t,
        out float distance
    )
    {
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        var native = ShapePoint.ToNative(points);
        if (Query.Value is { } query)
            return query.FindNearest(points, openEnded, detail, position, out segment, out t, out distance);
        byte found = 0;
        int nativeSegment = 0;
        float nativeT = 0f;
        float nativeDistance = 0f;
        fixed (FfiShapePoint* pointer = native)
            Check(
                NativeMethods.acacia_shape_outline_find_nearest(
                    (nint)pointer,
                    native.Length,
                    Flag(openEnded),
                    detail,
                    position.X,
                    position.Y,
                    (nint)(&found),
                    (nint)(&nativeSegment),
                    (nint)(&nativeT),
                    (nint)(&nativeDistance)
                )
            );
        segment = nativeSegment;
        t = nativeT;
        distance = nativeDistance;
        return found != 0;
    }

    public static unsafe void Split(
        ShapePoint start,
        ShapePoint end,
        float t,
        out ShapePoint newStart,
        out ShapePoint inserted,
        out ShapePoint newEnd
    )
    {
        if (!float.IsFinite(t))
            throw new ArgumentOutOfRangeException(nameof(t));
        var nativeStart = start.ToNative();
        var nativeEnd = end.ToNative();
        if (Query.Value is { } query)
        {
            query.Split(start, end, t, out newStart, out inserted, out newEnd);
            return;
        }
        FfiShapePoint outputStart = default;
        FfiShapePoint outputInserted = default;
        FfiShapePoint outputEnd = default;
        Check(
            NativeMethods.acacia_shape_outline_split(
                (nint)(&nativeStart),
                (nint)(&nativeEnd),
                t,
                (nint)(&outputStart),
                (nint)(&outputInserted),
                (nint)(&outputEnd)
            )
        );
        newStart = ShapePoint.FromNative(outputStart);
        inserted = ShapePoint.FromNative(outputInserted);
        newEnd = ShapePoint.FromNative(outputEnd);
    }

    public static unsafe bool IsClockwise(ReadOnlySpan<Vector2> outline)
    {
        foreach (var point in outline)
            RuntimeReferenceGuards.RequireFinite(point, nameof(outline));
        if (Query.Value is { } query)
            return query.IsClockwise(outline);
        fixed (Vector2* pointer = outline)
            return NativeMethods.acacia_shape_outline_is_clockwise((nint)pointer, outline.Length) != 0;
    }

    internal static byte Flag(bool value) => value ? (byte)1 : (byte)0;

    internal static int RequireCount(int count) =>
        count >= 0 ? count : throw new InvalidOperationException(NativeErrors.Describe("Native shape query failed"));

    internal static void Check(StatusCode status) => NativeErrors.ThrowIfFailed(status, "Native Terrain2D call failed");
}
