using System;
using Acacia.Engine.Cinemachine;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

public class AnimationCurveTests
{
    [Fact]
    public void Empty_EvaluatesToZero()
    {
        var curve = new AnimationCurve();
        Assert.Equal(0, curve.KeyCount);
        Assert.Equal(0f, curve.Evaluate(0f));
        Assert.Equal(0f, curve.Evaluate(-1f));
        Assert.Equal(0f, curve.Evaluate(100f));
    }

    [Fact]
    public void SingleKey_IsConstantEverywhere()
    {
        var curve = new AnimationCurve(new[] { 0.5f }, new[] { 7f });
        Assert.Equal(7f, curve.Evaluate(-10f));
        Assert.Equal(7f, curve.Evaluate(0.5f));
        Assert.Equal(7f, curve.Evaluate(10f));
    }

    [Fact]
    public void TwoKeys_LinearMidpoint()
    {
        var curve = new AnimationCurve(new[] { 0f, 1f }, new[] { 0f, 10f });
        Assert.Equal(0f, curve.Evaluate(0f), 5);
        Assert.Equal(5f, curve.Evaluate(0.5f), 5);
        Assert.Equal(10f, curve.Evaluate(1f), 5);
        Assert.Equal(2.5f, curve.Evaluate(0.25f), 5);
    }

    [Fact]
    public void ClampsOutsideRange()
    {
        var curve = new AnimationCurve(new[] { 1f, 2f }, new[] { 4f, 8f });
        Assert.Equal(4f, curve.Evaluate(0f), 5);   // below first key
        Assert.Equal(8f, curve.Evaluate(5f), 5);   // above last key
    }

    [Fact]
    public void UnsortedInput_IsSortedByTime()
    {
        var curve = new AnimationCurve(new[] { 2f, 0f, 1f }, new[] { 20f, 0f, 10f });
        Assert.Equal(new[] { 0f, 1f, 2f }, curve.Times);
        Assert.Equal(new[] { 0f, 10f, 20f }, curve.Values);
        Assert.Equal(5f, curve.Evaluate(0.5f), 5);
        Assert.Equal(15f, curve.Evaluate(1.5f), 5);
    }

    [Fact]
    public void MismatchedLengths_Throws()
    {
        Assert.Throws<ArgumentException>(() => new AnimationCurve(new[] { 0f, 1f }, new[] { 0f }));
    }

    [Fact]
    public void MultiSegment_InterpolatesWithinCorrectSegment()
    {
        var curve = new AnimationCurve(new[] { 0f, 1f, 2f, 3f }, new[] { 0f, 10f, 10f, 0f });
        Assert.Equal(5f, curve.Evaluate(0.5f), 5);    // rising segment
        Assert.Equal(10f, curve.Evaluate(1.5f), 5);   // flat segment
        Assert.Equal(5f, curve.Evaluate(2.5f), 5);    // falling segment
    }
}
