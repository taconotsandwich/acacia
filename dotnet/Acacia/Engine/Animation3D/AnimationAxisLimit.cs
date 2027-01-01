#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>How far a bone may turn about one axis, in radians.</summary>
public readonly record struct AnimationAxisLimit(AnimationAxisLimitKind Kind, float Min = 0f, float Max = 0f)
{
    public static AnimationAxisLimit Free => default;
    public static AnimationAxisLimit Locked => new(AnimationAxisLimitKind.Locked);

    public static AnimationAxisLimit Limited(float min, float max) => new(AnimationAxisLimitKind.Limited, min, max);
}
