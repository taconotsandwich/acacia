#nullable enable

namespace Acacia.Engine.Animation3D;

public readonly record struct AnimationAxisLimit(
    AnimationAxisLimitKind Kind,
    float MinDegrees = 0f,
    float MaxDegrees = 0f
)
{
    public static AnimationAxisLimit Free => default;
    public static AnimationAxisLimit Locked => new(AnimationAxisLimitKind.Locked);

    public static AnimationAxisLimit Limited(float minDegrees, float maxDegrees) =>
        new(AnimationAxisLimitKind.Limited, minDegrees, maxDegrees);
}
