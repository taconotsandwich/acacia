using System.Diagnostics;
using Acacia.Engine.Tweening;

namespace Acacia.Engine.Cinemachine;

/// <summary>
/// Evaluates the <see cref="Ease"/> easing functions used by Cinemachine blends
/// and signals. All evaluators clamp their input to [0, 1] and, for the
/// non-overshooting variants, satisfy f(0) = 0 and f(1) = 1. The Back, Elastic
/// and Bounce families overshoot mid-range but still resolve to 0 and 1 at the
/// endpoints.
/// </summary>
public static class EaseEvaluator
{
    // Standard easing constants (matching the conventional easings.net set).
    private const float BackC1 = 1.70158f;
    private const float BackC2 = BackC1 * 1.525f;
    private const float BackC3 = BackC1 + 1f;

    private const float ElasticC4 = 2f * MathF.PI / 3f;
    private const float ElasticC5 = 2f * MathF.PI / 4.5f;

    private const float BounceN1 = 7.5625f;
    private const float BounceD1 = 2.75f;

    /// <summary>
    /// Evaluates <paramref name="ease"/> at parameter <paramref name="t"/>,
    /// clamping <paramref name="t"/> into [0, 1] first.
    /// </summary>
    public static float Evaluate(Ease ease, float t)
    {
        CinemachineGuards.RequireEase(ease, nameof(ease));
        RuntimeReferenceGuards.RequireFinite(t, nameof(t));
        t = Math.Clamp(t, 0f, 1f);

        return ease switch
        {
            Ease.Linear => t,

            Ease.InSine => 1f - MathF.Cos(t * MathF.PI / 2f),
            Ease.OutSine => MathF.Sin(t * MathF.PI / 2f),
            Ease.InOutSine => -(MathF.Cos(MathF.PI * t) - 1f) / 2f,

            Ease.InQuad => t * t,
            Ease.OutQuad => 1f - (1f - t) * (1f - t),
            Ease.InOutQuad => t < 0.5f
                ? 2f * t * t
                : 1f - MathF.Pow(-2f * t + 2f, 2f) / 2f,

            Ease.InCubic => t * t * t,
            Ease.OutCubic => 1f - MathF.Pow(1f - t, 3f),
            Ease.InOutCubic => t < 0.5f
                ? 4f * t * t * t
                : 1f - MathF.Pow(-2f * t + 2f, 3f) / 2f,

            Ease.InQuart => t * t * t * t,
            Ease.OutQuart => 1f - MathF.Pow(1f - t, 4f),
            Ease.InOutQuart => t < 0.5f
                ? 8f * t * t * t * t
                : 1f - MathF.Pow(-2f * t + 2f, 4f) / 2f,

            Ease.InExpo => t == 0f ? 0f : MathF.Pow(2f, 10f * t - 10f),
            Ease.OutExpo => t == 1f ? 1f : 1f - MathF.Pow(2f, -10f * t),
            Ease.InOutExpo => InOutExpo(t),

            Ease.InBack => BackC3 * t * t * t - BackC1 * t * t,
            Ease.OutBack => 1f + BackC3 * MathF.Pow(t - 1f, 3f) + BackC1 * MathF.Pow(t - 1f, 2f),
            Ease.InOutBack => InOutBack(t),

            Ease.InElastic => InElastic(t),
            Ease.OutElastic => OutElastic(t),
            Ease.InOutElastic => InOutElastic(t),

            Ease.InBounce => 1f - OutBounce(1f - t),
            Ease.OutBounce => OutBounce(t),
            Ease.InOutBounce => t < 0.5f
                ? (1f - OutBounce(1f - 2f * t)) / 2f
                : (1f + OutBounce(2f * t - 1f)) / 2f,

            Ease.Spring => Spring(t),

            _ => throw new UnreachableException(),
        };
    }

    private static float InOutExpo(float t)
    {
        if (t == 0f) return 0f;
        if (t == 1f) return 1f;
        return t < 0.5f
            ? MathF.Pow(2f, 20f * t - 10f) / 2f
            : (2f - MathF.Pow(2f, -20f * t + 10f)) / 2f;
    }

    private static float InOutBack(float t)
    {
        return t < 0.5f
            ? MathF.Pow(2f * t, 2f) * ((BackC2 + 1f) * 2f * t - BackC2) / 2f
            : (MathF.Pow(2f * t - 2f, 2f) * ((BackC2 + 1f) * (t * 2f - 2f) + BackC2) + 2f) / 2f;
    }

    private static float InElastic(float t)
    {
        if (t == 0f) return 0f;
        if (t == 1f) return 1f;
        return -MathF.Pow(2f, 10f * t - 10f) * MathF.Sin((t * 10f - 10.75f) * ElasticC4);
    }

    private static float OutElastic(float t)
    {
        if (t == 0f) return 0f;
        if (t == 1f) return 1f;
        return MathF.Pow(2f, -10f * t) * MathF.Sin((t * 10f - 0.75f) * ElasticC4) + 1f;
    }

    private static float InOutElastic(float t)
    {
        if (t == 0f) return 0f;
        if (t == 1f) return 1f;
        return t < 0.5f
            ? -(MathF.Pow(2f, 20f * t - 10f) * MathF.Sin((20f * t - 11.125f) * ElasticC5)) / 2f
            : MathF.Pow(2f, -20f * t + 10f) * MathF.Sin((20f * t - 11.125f) * ElasticC5) / 2f + 1f;
    }

    private static float OutBounce(float t)
    {
        if (t < 1f / BounceD1)
        {
            return BounceN1 * t * t;
        }
        if (t < 2f / BounceD1)
        {
            t -= 1.5f / BounceD1;
            return BounceN1 * t * t + 0.75f;
        }
        if (t < 2.5f / BounceD1)
        {
            t -= 2.25f / BounceD1;
            return BounceN1 * t * t + 0.9375f;
        }
        t -= 2.625f / BounceD1;
        return BounceN1 * t * t + 0.984375f;
    }

    /// <summary>
    /// A damped-spring ease that overshoots once and settles to 1. Endpoints are
    /// exact: f(0) = 0 and f(1) = 1.
    /// </summary>
    private static float Spring(float t)
    {
        // Classic Unity-style spring curve, normalized so f(0)=0 and f(1)=1.
        return (MathF.Sin(t * MathF.PI * (0.2f + 2.5f * t * t * t)) * MathF.Pow(1f - t, 2.2f) + t)
               * (1f + 1.2f * (1f - t));
    }
}
