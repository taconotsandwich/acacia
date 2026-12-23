using System.Numerics;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Terrain2D;

/// <summary>
/// Answers what <see cref="Terrain2D"/>'s static members ask the native terrain, for a
/// host that cannot reach the runtime's exports; each member matches the native call it
/// stands in for.
/// </summary>
internal interface ITerrain2DQuery
{
    Vector2[] ComputeOutline(IReadOnlyList<SplinePoint2D> points, bool closed, int detail);

    bool TrySplitStyle(
        IReadOnlyList<SplinePoint2D> points,
        IReadOnlyList<ShapePointStyle> pointStyles,
        bool closed,
        float fraction,
        out int index,
        out ShapePointStyle style
    );
}
