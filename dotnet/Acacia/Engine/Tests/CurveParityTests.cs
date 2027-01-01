using System.Numerics;
using Acacia.Engine.Curves;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The <see cref="Curve{T}"/>, <see cref="CurveKey{T}"/> and <see cref="Ease"/> members that
/// match the Rust <c>acacia_curve</c> script API.
/// </summary>
public class CurveParityTests
{
    [Fact]
    public void FromPairs_SortsIntoALinearCurve()
    {
        var curve = Curve<float>.FromPairs(new[] { (2f, 4f), (0f, 0f) });
        Assert.Equal(CurveInterpolation.Linear, curve.Interpolation);
        Assert.Equal(2, curve.Count);
        Assert.False(curve.IsEmpty);
        Assert.Equal(2f, curve.Sample(1f));
        Assert.Equal(curve.Keys, Curve<float>.FromKeys(curve.Keys).Keys);
    }

    [Fact]
    public void Constant_HoldsOneValueEverywhere()
    {
        var curve = Curve<Vector2>.Constant(new Vector2(3f, -1f));
        Assert.Equal(1, curve.Count);
        Assert.Equal(new Vector2(3f, -1f), curve.Sample(-10f));
        Assert.Equal(new Vector2(3f, -1f), curve.Sample(10f));
    }

    [Fact]
    public void EmptyCurve_HasNoKeysAndCannotBeEvaluated()
    {
        var curve = new Curve<float>(Array.Empty<CurveKey<float>>());
        Assert.True(curve.IsEmpty);
        Assert.Equal(0, curve.Count);
        Assert.False(curve.TryEvaluate(0f, out float value));
        Assert.Equal(0f, value);
        Assert.False(curve.TryKey(0, out _));
    }

    [Fact]
    public void TryEvaluate_RefusesNonFiniteTimesAndSamplesOtherwise()
    {
        var curve = Curve<float>.FromPairs(new[] { (0f, 0f), (2f, 4f) });
        Assert.True(curve.TryEvaluate(1f, out float value));
        Assert.Equal(2f, value);
        Assert.False(curve.TryEvaluate(float.NaN, out _));
        Assert.False(curve.TryEvaluate(float.PositiveInfinity, out _));
    }

    [Fact]
    public void TryKey_ReadsInsideTheKeysOnly()
    {
        var curve = Curve<float>.FromPairs(new[] { (0f, 1f), (1f, 5f) });
        Assert.True(curve.TryKey(1, out CurveKey<float> key));
        Assert.Equal(new CurveKey<float>(1f, 5f), key);
        Assert.False(curve.TryKey(2, out _));
        Assert.False(curve.TryKey(-1, out _));
    }

    [Fact]
    public void StepIndex_IsTheLastKeyAtOrBeforeTheTime()
    {
        var curve = Curve<float>.FromPairs(new[] { (0f, 1f), (1f, 5f), (2f, 9f) });
        Assert.Equal(0, curve.StepIndex(-1f));
        Assert.Equal(0, curve.StepIndex(0.5f));
        Assert.Equal(1, curve.StepIndex(1f));
        Assert.Equal(2, curve.StepIndex(7f));
        Assert.Throws<ArgumentOutOfRangeException>(() => curve.StepIndex(float.NaN));
    }

    [Fact]
    public void WithEase_IsTheEasedKey()
    {
        Assert.Equal(new CurveKey<float>(1f, 2f, Ease.InQuad), CurveKey<float>.WithEase(1f, 2f, Ease.InQuad));
    }

    [Fact]
    public void BuiltInEases_HaveANameAndAnIndex()
    {
        Assert.Equal("InOutQuad", Ease.InOutQuad.BuiltInName);
        Assert.Equal((byte)6, Ease.InOutQuad.BuiltInIndex);
        Assert.Null(Ease.CssEase.BuiltInName);
        Assert.Null(Ease.CssEase.BuiltInIndex);
        Assert.Null(Ease.Back(EaseDirection.In, 1f).BuiltInIndex);
    }

    [Fact]
    public void TryEvaluate_EasesFiniteTimesAndRefusesTheRest()
    {
        Assert.True(Ease.InQuad.TryEvaluate(0.5f, out float value));
        Assert.Equal(0.25f, value, 1e-6f);
        Assert.False(Ease.InQuad.TryEvaluate(float.NaN, out value));
        Assert.Equal(0f, value);
    }

    [Fact]
    public void Steps_RefuseACountThatCannotClimb()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Ease.Steps(0));
        Assert.Throws<ArgumentOutOfRangeException>(() => Ease.Steps(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => Ease.Steps(1, StepPosition.JumpNone));
        Assert.Equal(0.5f, Ease.Steps(2).Evaluate(0.6f), 1e-6f);
    }

    [Fact]
    public void Normalized_SortsItsKeysAndNeedsTheUnitSpan()
    {
        var curve = Curve<float>.Normalized([new(1f, 4f), new(0f, 2f)], CurveInterpolation.Linear);
        Assert.Equal([0f, 1f], curve.Keys.Select(key => key.Time));
        Assert.Equal(3f, curve.Sample(0.5f), 1e-6f);
        Assert.ThrowsAny<ArgumentException>(() =>
            Curve<float>.Normalized([new(0f, 2f), new(0.5f, 4f)], CurveInterpolation.Linear)
        );
    }
}
