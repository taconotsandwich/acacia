#nullable enable

using Acacia.Engine.Curves;

namespace Acacia.Engine.Animation;

/// <summary>A blend into a played state. The default cuts.</summary>
public readonly record struct AnimationFade(float Seconds, Ease Curve)
{
    public static AnimationFade Fade(float seconds, Ease curve = default) => new(seconds, curve);
}
