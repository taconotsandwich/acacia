using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor.Terrain2D;

/// <summary>
/// Answers <see cref="Acacia.Engine.Terrain2D.Terrain2D"/>'s static members through the
/// terrain2d package's editor host routes, which run the runtime's terrain, where the
/// runtime's exports cannot be reached.
/// </summary>
internal sealed class EditorTerrain2DQuery : ITerrain2DQuery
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

    public Vector2[] ComputeOutline(IReadOnlyList<SplinePoint2D> points, bool closed, int detail) =>
        Invoke(() =>
            EditorApi.Invoke<Vector2[]>(
                RouteIds.EDITOR_SESSION_TERRAIN2D_COMPUTE_OUTLINE,
                EditorApi.Arg("points", points),
                EditorApi.Arg("closed", closed),
                EditorApi.Arg("detail", detail)
            )
        );

    public bool TrySplitStyle(
        IReadOnlyList<SplinePoint2D> points,
        IReadOnlyList<ShapePointStyle> pointStyles,
        bool closed,
        float fraction,
        out int index,
        out ShapePointStyle style
    )
    {
        var answer = Invoke(() =>
            EditorApi.Invoke<EditorTerrain2DSplitStyle>(
                RouteIds.EDITOR_SESSION_TERRAIN2D_SPLIT_STYLE,
                EditorApi.Arg("points", points),
                EditorApi.Arg("styles", pointStyles),
                EditorApi.Arg("closed", closed),
                EditorApi.Arg("fraction", fraction)
            )
        );
        index = answer.Index;
        style = answer.Style;
        return answer.Found;
    }
}
