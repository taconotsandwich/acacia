using System.Numerics;

namespace Acacia.Engine.Terrain2D;

public enum ShapeTangentMode : byte { Linear, Continuous, Broken }

public enum ShapeCornerKind : byte
{
    OuterTopLeft, OuterTopRight, OuterBottomLeft, OuterBottomRight,
    InnerTopLeft, InnerTopRight, InnerBottomLeft, InnerBottomRight,
}

public readonly record struct ShapePoint(
    Vector2 Position,
    Vector2 LeftTangent = default,
    Vector2 RightTangent = default,
    ShapeTangentMode Mode = ShapeTangentMode.Linear,
    float Height = 1f,
    int SpriteVariant = 0,
    bool Corner = true)
{
    internal FfiShapePoint ToNative()
    {
        RuntimeReferenceGuards.RequireFinite(Position, nameof(Position));
        RuntimeReferenceGuards.RequireFinite(LeftTangent, nameof(LeftTangent));
        RuntimeReferenceGuards.RequireFinite(RightTangent, nameof(RightTangent));
        if ((byte)Mode > (byte)ShapeTangentMode.Broken)
            throw new ArgumentOutOfRangeException(nameof(Mode));
        if (!float.IsFinite(Height) || Height < 0f)
            throw new ArgumentOutOfRangeException(nameof(Height));
        return new FfiShapePoint
        {
            PositionX = Position.X,
            PositionY = Position.Y,
            LeftTangentX = LeftTangent.X,
            LeftTangentY = LeftTangent.Y,
            RightTangentX = RightTangent.X,
            RightTangentY = RightTangent.Y,
            Height = Height,
            SpriteVariant = SpriteVariant,
            Mode = (byte)Mode,
            Corner = Corner ? (byte)1 : (byte)0,
        };
    }

    internal static ShapePoint FromNative(FfiShapePoint point) => new(
        new Vector2(point.PositionX, point.PositionY),
        new Vector2(point.LeftTangentX, point.LeftTangentY),
        new Vector2(point.RightTangentX, point.RightTangentY),
        (ShapeTangentMode)point.Mode, point.Height, point.SpriteVariant, point.Corner != 0);

    internal static FfiShapePoint[] ToNative(ReadOnlySpan<ShapePoint> points)
    {
        var native = new FfiShapePoint[points.Length];
        for (int index = 0; index < points.Length; index++)
            native[index] = points[index].ToNative();
        return native;
    }
}
