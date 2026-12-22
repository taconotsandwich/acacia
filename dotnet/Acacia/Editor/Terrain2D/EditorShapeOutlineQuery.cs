using System.Numerics;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor.Terrain2D;

internal sealed class EditorShapeOutlineQuery : IShapeOutlineQuery
{
    public Vector2[] Compute(ReadOnlySpan<ShapePoint> points, bool openEnded, int detail) =>
        EditorApi.Invoke<Vector2[]>(
            RouteIds.EDITOR_SESSION_SHAPE_OUTLINE_COMPUTE,
            EditorApi.Arg("points", points.ToArray()),
            EditorApi.Arg("openEnded", openEnded),
            EditorApi.Arg("detail", detail)
        );

    public Vector2 Evaluate(ReadOnlySpan<ShapePoint> points, bool openEnded, int segment, float t) =>
        EditorApi.Invoke<Vector2>(
            RouteIds.EDITOR_SESSION_SHAPE_OUTLINE_EVALUATE,
            EditorApi.Arg("points", points.ToArray()),
            EditorApi.Arg("openEnded", openEnded),
            EditorApi.Arg("segment", segment),
            EditorApi.Arg("t", t)
        );

    public bool FindNearest(
        ReadOnlySpan<ShapePoint> points,
        bool openEnded,
        int detail,
        Vector2 position,
        out int segment,
        out float t,
        out float distance
    )
    {
        var nearest = EditorApi.Invoke<EditorShapeOutlineNearest>(
            RouteIds.EDITOR_SESSION_SHAPE_OUTLINE_FIND_NEAREST,
            EditorApi.Arg("points", points.ToArray()),
            EditorApi.Arg("openEnded", openEnded),
            EditorApi.Arg("detail", detail),
            EditorApi.Arg("position", position)
        );
        segment = nearest.Segment;
        t = nearest.T;
        distance = nearest.Distance;
        return nearest.Found;
    }

    public void Split(
        ShapePoint start,
        ShapePoint end,
        float t,
        out ShapePoint newStart,
        out ShapePoint inserted,
        out ShapePoint newEnd
    )
    {
        var points = EditorApi.Invoke<ShapePoint[]>(
            RouteIds.EDITOR_SESSION_SHAPE_OUTLINE_SPLIT,
            EditorApi.Arg("start", start),
            EditorApi.Arg("end", end),
            EditorApi.Arg("t", t)
        );
        if (points.Length != 3)
            throw new InvalidOperationException("Shape split must return three points.");
        (newStart, inserted, newEnd) = (points[0], points[1], points[2]);
    }

    public bool IsClockwise(ReadOnlySpan<Vector2> outline) =>
        EditorApi.Invoke<bool>(
            RouteIds.EDITOR_SESSION_SHAPE_OUTLINE_IS_CLOCKWISE,
            EditorApi.Arg("outline", outline.ToArray())
        );
}
