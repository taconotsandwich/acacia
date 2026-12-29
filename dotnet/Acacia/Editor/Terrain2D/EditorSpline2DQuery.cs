using System.Numerics;
using Acacia.Engine.Curves;

namespace Acacia.Editor.Terrain2D;

/// <summary>
/// Answers <see cref="Spline2D"/> through the terrain2d package's editor host routes, which
/// run the runtime's spline, so an editor tool samples splines where the runtime's exports
/// cannot be reached.
/// </summary>
internal sealed class EditorSpline2DQuery : ISpline2DQuery
{
    public void Validate(IReadOnlyList<SplinePoint2D> points) =>
        EditorApi.InvokeRuntimeAdapter(RouteIds.EDITOR_SESSION_SPLINE2D_VALIDATE, EditorApi.Arg("points", points));

    public float Length(IReadOnlyList<SplinePoint2D> points, bool closed) =>
        EditorApi.InvokeRuntimeAdapter<float>(
            RouteIds.EDITOR_SESSION_SPLINE2D_LENGTH,
            EditorApi.Arg("points", points),
            EditorApi.Arg("closed", closed)
        );

    public (Vector2 Position, Vector2 Tangent, float Rotation) Sample(
        IReadOnlyList<SplinePoint2D> points,
        bool closed,
        float at,
        bool byDistance
    )
    {
        var sample = EditorApi.InvokeRuntimeAdapter<EditorSpline2DSample>(
            RouteIds.EDITOR_SESSION_SPLINE2D_SAMPLE,
            EditorApi.Arg("points", points),
            EditorApi.Arg("closed", closed),
            EditorApi.Arg("at", at),
            EditorApi.Arg("byDistance", byDistance)
        );
        return (sample.Position, sample.Tangent, sample.Rotation);
    }

    public bool TryClosestPoint(
        IReadOnlyList<SplinePoint2D> points,
        bool closed,
        Vector2 position,
        out SplineNearest2D nearest
    )
    {
        var answer = EditorApi.InvokeRuntimeAdapter<EditorSpline2DNearest>(
            RouteIds.EDITOR_SESSION_SPLINE2D_CLOSEST_POINT,
            EditorApi.Arg("points", points),
            EditorApi.Arg("closed", closed),
            EditorApi.Arg("position", position)
        );
        nearest = new SplineNearest2D(answer.Fraction, answer.Position, answer.Distance);
        return answer.Found;
    }

    public SplinePoint2D[] Split(IReadOnlyList<SplinePoint2D> points, bool closed, float fraction) =>
        EditorApi.InvokeRuntimeAdapter<SplinePoint2D[]>(
            RouteIds.EDITOR_SESSION_SPLINE2D_SPLIT,
            EditorApi.Arg("points", points),
            EditorApi.Arg("closed", closed),
            EditorApi.Arg("fraction", fraction)
        );
}
