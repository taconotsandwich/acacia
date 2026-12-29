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
    private static T Invoke<T>(Func<T> call)
    {
        try
        {
            return call();
        }
        catch (EditorHostException ex)
            when (ex.Kind is EditorHostErrorKind.InvalidArguments or EditorHostErrorKind.Validation)
        {
            throw new ArgumentException(ex.Message, ex);
        }
    }

    public void Validate(IReadOnlyList<SplinePoint2D> points) =>
        Invoke(() =>
        {
            EditorApi.Invoke(RouteIds.EDITOR_SESSION_SPLINE2D_VALIDATE, EditorApi.Arg("points", points));
            return 0;
        });

    public float Length(IReadOnlyList<SplinePoint2D> points, bool closed) =>
        Invoke(() =>
            EditorApi.Invoke<float>(
                RouteIds.EDITOR_SESSION_SPLINE2D_LENGTH,
                EditorApi.Arg("points", points),
                EditorApi.Arg("closed", closed)
            )
        );

    public (Vector2 Position, Vector2 Tangent, float Rotation) Sample(
        IReadOnlyList<SplinePoint2D> points,
        bool closed,
        float at,
        bool byDistance
    )
    {
        var sample = Invoke(() =>
            EditorApi.Invoke<EditorSpline2DSample>(
                RouteIds.EDITOR_SESSION_SPLINE2D_SAMPLE,
                EditorApi.Arg("points", points),
                EditorApi.Arg("closed", closed),
                EditorApi.Arg("at", at),
                EditorApi.Arg("byDistance", byDistance)
            )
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
        var answer = Invoke(() =>
            EditorApi.Invoke<EditorSpline2DNearest>(
                RouteIds.EDITOR_SESSION_SPLINE2D_CLOSEST_POINT,
                EditorApi.Arg("points", points),
                EditorApi.Arg("closed", closed),
                EditorApi.Arg("position", position)
            )
        );
        nearest = new SplineNearest2D(answer.Fraction, answer.Position, answer.Distance);
        return answer.Found;
    }

    public SplinePoint2D[] Split(IReadOnlyList<SplinePoint2D> points, bool closed, float fraction) =>
        Invoke(() =>
            EditorApi.Invoke<SplinePoint2D[]>(
                RouteIds.EDITOR_SESSION_SPLINE2D_SPLIT,
                EditorApi.Arg("points", points),
                EditorApi.Arg("closed", closed),
                EditorApi.Arg("fraction", fraction)
            )
        );
}
