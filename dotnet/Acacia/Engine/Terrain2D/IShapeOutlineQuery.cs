using System.Numerics;

namespace Acacia.Engine.Terrain2D;

internal interface IShapeOutlineQuery
{
    Vector2[] Compute(ReadOnlySpan<ShapePoint> points, bool openEnded, int detail);
    Vector2 Evaluate(ReadOnlySpan<ShapePoint> points, bool openEnded, int segment, float t);
    bool FindNearest(
        ReadOnlySpan<ShapePoint> points,
        bool openEnded,
        int detail,
        Vector2 position,
        out int segment,
        out float t,
        out float distance
    );
    void Split(
        ShapePoint start,
        ShapePoint end,
        float t,
        out ShapePoint newStart,
        out ShapePoint inserted,
        out ShapePoint newEnd
    );
    bool IsClockwise(ReadOnlySpan<Vector2> outline);
}
