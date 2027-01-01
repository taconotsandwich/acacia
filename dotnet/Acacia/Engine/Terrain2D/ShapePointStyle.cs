namespace Acacia.Engine.Terrain2D;

/// <summary>
/// How a <see cref="Terrain2D"/> draws one point of its spline: the edge
/// <see cref="Height"/> there, the <see cref="SpriteVariant"/> of the segment the point
/// starts, and whether a <see cref="Corner"/> sprite may replace the joint. A terrain
/// keeps one style per spline point in its <see cref="Terrain2D.PointStyles"/>. What is
/// left unset is height 1, the first sprite variant and a corner.
/// </summary>
public readonly struct ShapePointStyle : IEquatable<ShapePointStyle>
{
    private readonly float? _height;
    private readonly bool _noCorner;

    public ShapePointStyle(float height, int spriteVariant = 0, bool corner = true)
    {
        Height = height;
        SpriteVariant = spriteVariant;
        Corner = corner;
    }

    /// <summary>The scale of the edge thickness at the point, 1 unless set.</summary>
    public float Height
    {
        get => _height ?? 1f;
        init => _height = value;
    }

    /// <summary>The sprite drawn for the segment the point starts, an index within its angle range.</summary>
    public int SpriteVariant { get; init; }

    /// <summary>Whether a corner sprite may replace the joint at the point, as it may unless set.</summary>
    public bool Corner
    {
        get => !_noCorner;
        init => _noCorner = !value;
    }

    public bool Equals(ShapePointStyle other) =>
        Height.Equals(other.Height) && SpriteVariant == other.SpriteVariant && Corner == other.Corner;

    public override bool Equals(object? obj) => obj is ShapePointStyle other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Height, SpriteVariant, Corner);

    public static bool operator ==(ShapePointStyle left, ShapePointStyle right) => left.Equals(right);

    public static bool operator !=(ShapePointStyle left, ShapePointStyle right) => !left.Equals(right);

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
