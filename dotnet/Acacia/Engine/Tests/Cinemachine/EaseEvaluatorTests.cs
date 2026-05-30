using System;
using Acacia.Engine.Cinemachine;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

public class EaseEvaluatorTests
{
    public static TheoryData<Ease> AllEases()
    {
        var data = new TheoryData<Ease>();
        foreach (Ease e in Enum.GetValues<Ease>())
            data.Add(e);
        return data;
    }

    [Theory]
    [MemberData(nameof(AllEases))]
    public void Evaluate_Endpoints_AreZeroAndOne(Ease ease)
    {
        Assert.Equal(0f, EaseEvaluator.Evaluate(ease, 0f), 3);
        Assert.Equal(1f, EaseEvaluator.Evaluate(ease, 1f), 3);
    }

    [Theory]
    [MemberData(nameof(AllEases))]
    public void Evaluate_ClampsInputBelowZeroAndAboveOne(Ease ease)
    {
        // Out-of-range t must clamp to the endpoint results, never NaN/Inf.
        float below = EaseEvaluator.Evaluate(ease, -5f);
        float above = EaseEvaluator.Evaluate(ease, 5f);

        Assert.Equal(0f, below, 3);
        Assert.Equal(1f, above, 3);
        Assert.False(float.IsNaN(below) || float.IsInfinity(below));
        Assert.False(float.IsNaN(above) || float.IsInfinity(above));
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
    public void Linear_AtHalf_IsHalf()
    {
        Assert.Equal(0.5f, EaseEvaluator.Evaluate(Ease.Linear, 0.5f), 5);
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
