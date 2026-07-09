namespace Acacia.Engine.Tweening;

/// <summary>
/// In-process evaluator for the 26 Penner-style easing functions identified by <see cref="Ease"/>.
/// </summary>
/// <remarks>
/// <para>
/// The Tweening runtime evaluates ease curves Rust-side via FFI. The timeline system runs
/// entirely in managed C# and must not pay FFI cost on every blend-weight computation, so this
/// evaluator mirrors <c>crates/acacia-tween/src/ease.rs</c> exactly. Every public surface here
/// is a literal port of the Rust formulas; the two implementations must produce bit-for-bit
/// identical results modulo cross-platform float subtleties.
/// </para>
/// <para>
/// Inputs outside <c>[0, 1]</c> are not clamped here -- callers that need clamping should do
/// it explicitly. This matches the Rust reference and gives extrapolation modes the headroom
/// they need.
/// </para>
/// </remarks>
public static class EaseEvaluator
{
    private const float Pi = MathF.PI;

    // Back-ease constants per the standard Penner forms.
    private const float BackC1 = 1.70158f;
    private const float BackC2 = BackC1 * 1.525f;
    private const float BackC3 = BackC1 + 1f;

    // Elastic constants: c4 = 2π/3, c5 = 2π/4.5.
    private static readonly float ElasticC4 = (2f * Pi) / 3f;
    private static readonly float ElasticC5 = (2f * Pi) / 4.5f;

    // Bounce piecewise constants.
    private const float BounceN1 = 7.5625f;
    private const float BounceD1 = 2.75f;

    /// <summary>Evaluate the easing function for <paramref name="ease"/> at <paramref name="t"/>.</summary>
    public static float Evaluate(Ease ease, float t)
    {
        if (!float.IsFinite(t))
            throw new ArgumentOutOfRangeException(nameof(t), t, "Ease input must be finite.");

        return ease switch
        {
            Ease.Linear => t,
            Ease.InSine => 1f - MathF.Cos(t * Pi / 2f),
            Ease.OutSine => MathF.Sin(t * Pi / 2f),
            Ease.InOutSine => -(MathF.Cos(Pi * t) - 1f) / 2f,
            Ease.InQuad => t * t,
            Ease.OutQuad => OutQuad(t),
            Ease.InOutQuad => InOutQuad(t),
            Ease.InCubic => t * t * t,
            Ease.OutCubic => OutCubic(t),
            Ease.InOutCubic => InOutCubic(t),
            Ease.InQuart => t * t * t * t,
            Ease.OutQuart => OutQuart(t),
            Ease.InOutQuart => InOutQuart(t),
            Ease.InExpo => InExpo(t),
            Ease.OutExpo => OutExpo(t),
            Ease.InOutExpo => InOutExpo(t),
            Ease.InBack => BackC3 * t * t * t - BackC1 * t * t,
            Ease.OutBack => OutBack(t),
            Ease.InOutBack => InOutBack(t),
            Ease.InElastic => InElastic(t),
            Ease.OutElastic => OutElastic(t),
            Ease.InOutElastic => InOutElastic(t),
            Ease.InBounce => 1f - OutBounce(1f - t),
            Ease.OutBounce => OutBounce(t),
            Ease.InOutBounce => InOutBounce(t),
            Ease.Spring => Spring(t),
            _ => throw new ArgumentOutOfRangeException(nameof(ease), ease, "Unsupported ease value."),
        };
    }

    private static float OutQuad(float t) { float u = 1f - t; return 1f - u * u; }

    private static float InOutQuad(float t)
    {
        if (t < 0.5f) return 2f * t * t;
        float u = -2f * t + 2f;
        return 1f - (u * u) / 2f;
    }

    private static float OutCubic(float t) { float u = 1f - t; return 1f - u * u * u; }

    private static float InOutCubic(float t)
    {
        if (t < 0.5f) return 4f * t * t * t;
        float u = -2f * t + 2f;
        return 1f - (u * u * u) / 2f;
    }

    private static float OutQuart(float t) { float u = 1f - t; return 1f - u * u * u * u; }

    private static float InOutQuart(float t)
    {
        if (t < 0.5f) return 8f * t * t * t * t;
        float u = -2f * t + 2f;
        return 1f - (u * u * u * u) / 2f;
    }

    private static float InExpo(float t) => t == 0f ? 0f : MathF.Pow(2f, 10f * t - 10f);

    private static float OutExpo(float t) => t == 1f ? 1f : 1f - MathF.Pow(2f, -10f * t);

    private static float InOutExpo(float t)
    {
        if (t == 0f) return 0f;
        if (t == 1f) return 1f;
        if (t < 0.5f) return MathF.Pow(2f, 20f * t - 10f) / 2f;
        return (2f - MathF.Pow(2f, -20f * t + 10f)) / 2f;
    }

    private static float OutBack(float t) { float u = t - 1f; return 1f + BackC3 * u * u * u + BackC1 * u * u; }

    private static float InOutBack(float t)
    {
        if (t < 0.5f)
        {
            float x = 2f * t;
            return (x * x * ((BackC2 + 1f) * x - BackC2)) / 2f;
        }
        else
        {
            float x = 2f * t - 2f;
            return (x * x * ((BackC2 + 1f) * x + BackC2) + 2f) / 2f;
        }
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
        if (t < 0.5f)
            return -(MathF.Pow(2f, 20f * t - 10f) * MathF.Sin((20f * t - 11.125f) * ElasticC5)) / 2f;
        return (MathF.Pow(2f, -20f * t + 10f) * MathF.Sin((20f * t - 11.125f) * ElasticC5)) / 2f + 1f;
    }

    private static float OutBounce(float t)
    {
        if (t < 1f / BounceD1) return BounceN1 * t * t;
        if (t < 2f / BounceD1) { float x = t - 1.5f / BounceD1; return BounceN1 * x * x + 0.75f; }
        if (t < 2.5f / BounceD1) { float x = t - 2.25f / BounceD1; return BounceN1 * x * x + 0.9375f; }
        { float x = t - 2.625f / BounceD1; return BounceN1 * x * x + 0.984375f; }
    }

    private static float InOutBounce(float t)
    {
        if (t < 0.5f) return (1f - OutBounce(1f - 2f * t)) / 2f;
        return (1f + OutBounce(2f * t - 1f)) / 2f;
    }

    /// <summary>
    /// Damped cosine, anchored so f(0) = 0 and f(1) = 1 exactly. Matches Rust's `spring`
    /// implementation; not a physical spring solver.
    /// </summary>
    private static float Spring(float t)
    {
        if (t <= 0f) return 0f;
        if (t >= 1f) return 1f;

        static float G(float x) => 1f - MathF.Cos(x * Pi * 4.5f) * MathF.Exp(-x * 6f);
        float g0 = G(0f);
        float g1 = G(1f);
        return (G(t) - g0) / (g1 - g0);
    }
}
