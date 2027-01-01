#nullable enable

namespace Acacia.Engine.Terrain2D;

/// <summary>Why a <see cref="Terrain2D"/> call failed.</summary>
public enum Terrain2DError : byte
{
    /// <summary>The points do not form a spline.</summary>
    Spline = 0,

    /// <summary>A point height is negative or not finite.</summary>
    PointHeight = 1,

    /// <summary>The styles do not number the points of the spline.</summary>
    PointStyleCount = 2,

    /// <summary>No point has the index.</summary>
    PointIndex = 3,

    /// <summary>A detail is outside 1 through 64.</summary>
    Detail = 4,

    /// <summary>The corner angle threshold is outside 0 through pi radians.</summary>
    CornerAngle = 5,

    /// <summary>The fill pixels per unit are not finite and positive.</summary>
    FillPixelsPerUnit = 6,

    /// <summary>The collider offset or the split fraction is not finite.</summary>
    NonFinite = 7,
}
