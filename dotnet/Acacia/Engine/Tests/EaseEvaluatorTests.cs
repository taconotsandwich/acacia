using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Boundary-condition coverage for every <see cref="Ease"/> variant. The full Penner formulas
/// are validated by the Rust reference test suite
/// (<c>crates/acacia-tween/tests/integration/ease_tests.rs</c>);
/// these tests pin the C# invariants every variant must satisfy and a few midpoint values for
/// the most-used curves.
/// </summary>
public class EaseEvaluatorTests
{
    private const float Tol = 1e-5f;

    public static IEnumerable<object[]> AllEases() =>
        Enum.GetValues<Ease>().Select(e => new object[] { e });

    [Theory]
    [MemberData(nameof(AllEases))]
    public void Evaluate_AtZero_ReturnsZero(Ease ease)
    {
        Assert.Equal(0f, EaseEvaluator.Evaluate(ease, 0f), Tol);
    }

    [Theory]
    [MemberData(nameof(AllEases))]
    public void Evaluate_AtOne_ReturnsOne(Ease ease)
    {
        Assert.Equal(1f, EaseEvaluator.Evaluate(ease, 1f), Tol);
    }

    [Fact]
    public void Linear_IsIdentity()
    {
        for (int i = 0; i <= 10; i++)
        {
            float t = i / 10f;
            Assert.Equal(t, EaseEvaluator.Evaluate(Ease.Linear, t), Tol);
        }
    }

    [Fact]
    public void Evaluate_RejectsInvalidInputs()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => EaseEvaluator.Evaluate((Ease)200, 0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => EaseEvaluator.Evaluate(Ease.Linear, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => EaseEvaluator.Evaluate(Ease.Linear, float.PositiveInfinity));
    }

    [Fact]
    public void InQuad_Midpoint_IsQuarter()
    {
        Assert.Equal(0.25f, EaseEvaluator.Evaluate(Ease.InQuad, 0.5f), Tol);
    }

    [Fact]
    public void OutQuad_Midpoint_IsThreeQuarters()
    {
        Assert.Equal(0.75f, EaseEvaluator.Evaluate(Ease.OutQuad, 0.5f), Tol);
    }

    [Fact]
    public void InCubic_Midpoint_IsEighth()
    {
        Assert.Equal(0.125f, EaseEvaluator.Evaluate(Ease.InCubic, 0.5f), Tol);
    }

    [Fact]
    public void InOutSine_Midpoint_IsHalf()
    {
        Assert.Equal(0.5f, EaseEvaluator.Evaluate(Ease.InOutSine, 0.5f), Tol);
    }

    [Theory]
    [MemberData(nameof(AllEases))]
    public void Evaluate_NeverProducesNaNOnInteriorGrid(Ease ease)
    {
        for (int i = 0; i <= 100; i++)
        {
            float t = i / 100f;
            float v = EaseEvaluator.Evaluate(ease, t);
            Assert.False(float.IsNaN(v) || float.IsInfinity(v), $"{ease} at t={t} -> {v}");
        }
    }

    [Fact]
    public void InOutQuad_IsMonotonicNonDecreasing()
    {
        float prev = float.NegativeInfinity;
        for (int i = 0; i <= 200; i++)
        {
            float t = i / 200f;
            float v = EaseEvaluator.Evaluate(Ease.InOutQuad, t);
            Assert.True(v >= prev - 1e-5f, $"not monotonic at t={t}: {v} < {prev}");
            prev = v;
        }
    }

    [Fact]
    public void OutBack_OvershootsAboveOneSomewhere()
    {
        bool overshot = false;
        for (int i = 0; i < 100; i++)
        {
            float t = i / 100f;
            if (EaseEvaluator.Evaluate(Ease.OutBack, t) > 1.0001f)
            {
                overshot = true;
                break;
            }
        }
        Assert.True(overshot, "OutBack should exceed 1 in (0,1)");
    }

    [Fact]
    public void OutBounce_StaysWithinUnitRange()
    {
        for (int i = 0; i <= 100; i++)
        {
            float t = i / 100f;
            float v = EaseEvaluator.Evaluate(Ease.OutBounce, t);
            Assert.InRange(v, -0.0001f, 1.0001f);
        }
    }
}
