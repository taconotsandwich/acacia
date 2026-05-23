using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Boundary-condition coverage for every <see cref="Ease"/> variant. The full Penner formulas
/// are validated by the Rust reference test suite (<c>crates/acacia-tween/tests/ease_tests.rs</c>);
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
}
