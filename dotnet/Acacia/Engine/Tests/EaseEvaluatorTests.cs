using Acacia.Engine.Curves;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Boundary-condition coverage for every built-in <see cref="Ease"/> variant. The full
/// Penner formulas and shared CSS/Script parity are validated by the Rust reference test
/// suite (<c>crates/acacia-curve</c>); these tests pin the C# invariants every variant must
/// satisfy and a few midpoint values for the most-used curves.
/// </summary>
public class EaseEvaluatorTests
{
    private const float Tol = 1e-5f;

    public static IEnumerable<object[]> AllEases() => Ease.BuiltInAll.Select(e => new object[] { e });

    [Theory]
    [MemberData(nameof(AllEases))]
    public void Evaluate_AtZero_ReturnsZero(Ease ease)
    {
        Assert.Equal(0f, ease.Evaluate(0f), Tol);
    }

    [Theory]
    [MemberData(nameof(AllEases))]
    public void Evaluate_AtOne_ReturnsOne(Ease ease)
    {
        Assert.Equal(1f, ease.Evaluate(1f), Tol);
    }

    [Fact]
    public void Linear_IsIdentity()
    {
        for (int i = 0; i <= 10; i++)
        {
            float t = i / 10f;
            Assert.Equal(t, Ease.Linear.Evaluate(t), Tol);
        }
    }

    [Fact]
    public void Evaluate_RejectsInvalidInputs()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Ease.FromBuiltInIndex(200));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Ease(new FfiEase { Tag = 200 }).Evaluate(0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(() => Ease.Linear.Evaluate(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => Ease.Linear.Evaluate(float.PositiveInfinity));
    }

    [Fact]
    public void InQuad_Midpoint_IsQuarter()
    {
        Assert.Equal(0.25f, Ease.InQuad.Evaluate(0.5f), Tol);
    }

    [Fact]
    public void OutQuad_Midpoint_IsThreeQuarters()
    {
        Assert.Equal(0.75f, Ease.OutQuad.Evaluate(0.5f), Tol);
    }

    [Fact]
    public void InCubic_Midpoint_IsEighth()
    {
        Assert.Equal(0.125f, Ease.InCubic.Evaluate(0.5f), Tol);
    }

    [Fact]
    public void InOutSine_Midpoint_IsHalf()
    {
        Assert.Equal(0.5f, Ease.InOutSine.Evaluate(0.5f), Tol);
    }

    [Fact]
    public void CssKeywords_MatchCubicBezierDefinitions()
    {
        Assert.Equal(Ease.CubicBezier(0.25f, 0.1f, 0.25f, 1.0f), Ease.CssEase);
        Assert.Equal(Ease.CubicBezier(0.42f, 0.0f, 1.0f, 1.0f), Ease.EaseIn);
        Assert.Equal(Ease.CubicBezier(0.0f, 0.0f, 0.58f, 1.0f), Ease.EaseOut);
        Assert.Equal(Ease.CubicBezier(0.42f, 0.0f, 0.58f, 1.0f), Ease.EaseInOut);
    }

    [Theory]
    [MemberData(nameof(AllEases))]
    public void Evaluate_NeverProducesNaNOnInteriorGrid(Ease ease)
    {
        for (int i = 0; i <= 100; i++)
        {
            float t = i / 100f;
            float v = ease.Evaluate(t);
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
            float v = Ease.InOutQuad.Evaluate(t);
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
            if (Ease.OutBack.Evaluate(t) > 1.0001f)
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
            float v = Ease.OutBounce.Evaluate(t);
            Assert.InRange(v, -0.0001f, 1.0001f);
        }
    }
}
