namespace Acacia.Engine.Terrain2D;

/// <summary>
/// How a <see cref="Terrain2D"/> draws one point of its spline: the edge
/// <see cref="Height"/> there, the <see cref="SpriteVariant"/> of the segment the point
/// starts, and whether a <see cref="Corner"/> sprite may replace the joint. A terrain
/// keeps one style per spline point in its <see cref="Terrain2D.PointStyles"/>.
/// </summary>
public readonly record struct ShapePointStyle(float Height, int SpriteVariant, bool Corner)
{
    /// <summary>The style of a new point: height 1, the first sprite variant and a corner.</summary>
    public ShapePointStyle()
        : this(1f, 0, true) { }

    internal FfiShapePointStyle ToNative()
    {
        if (!float.IsFinite(Height) || Height < 0f)
            throw new ArgumentOutOfRangeException(nameof(Height));
        return new FfiShapePointStyle
        {
            Height = Height,
            SpriteVariant = SpriteVariant,
            Corner = Corner ? (byte)1 : (byte)0,
        };
    }

    internal static ShapePointStyle FromNative(FfiShapePointStyle style) =>
        new(style.Height, style.SpriteVariant, style.Corner != 0);
}
