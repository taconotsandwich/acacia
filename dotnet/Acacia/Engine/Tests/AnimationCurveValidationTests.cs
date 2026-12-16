using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationCurveValidationTests
{
    public static TheoryData<float> NonFinite =>
        new()
        {
            float.NaN,
            BitConverter.Int32BitsToSingle(0x7FC0_0000),
            float.NegativeInfinity,
            float.PositiveInfinity,
        };

    [Theory]
    [MemberData(nameof(NonFinite))]
    public void RejectsNonFiniteKeyTimesAndFloatingPointValues(float invalid)
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new Curve<int>(new[] { new CurveKey<int>(invalid, 1) }, CurveInterpolation.Step)
        );
        RejectValue(invalid);
        RejectValue(new Vector2(1f, invalid));
        RejectValue(new Vector3(1f, invalid, 1f));
        RejectValue(new Vector4(1f, 1f, 1f, invalid));
        RejectValue(new Quaternion(invalid, 0f, 0f, 1f));
    }

    private static void RejectValue<T>(T value) =>
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new Curve<T>(new[] { new CurveKey<T>(0f, value) }, CurveInterpolation.Linear)
        );

    [Theory]
    [InlineData(1f, 1f)]
    [InlineData(0f, -0f)]
    public void RejectsDuplicateTimesEvenWhenSeparatedInInput(float first, float duplicate)
    {
        Assert.Throws<ArgumentException>(() =>
            new Curve<float>(
                new[] { new CurveKey<float>(first, 1f), new(2f, 2f), new(duplicate, 3f) },
                CurveInterpolation.Linear
            )
        );
    }

    [Theory]
    [MemberData(nameof(NonFinite))]
    public void RejectsNonFiniteSamplingForEveryCurveSizeAndValueType(float invalid)
    {
        foreach (int count in new[] { 0, 1, 3 })
        {
            RejectSample(count, invalid, 1f, static (c, t) => c.Sample(t));
            RejectSample(count, invalid, Vector2.One, static (c, t) => c.Sample(t));
            RejectSample(count, invalid, Vector3.One, static (c, t) => c.Sample(t));
            RejectSample(count, invalid, Vector4.One, static (c, t) => c.Sample(t));
            RejectSample(count, invalid, Quaternion.Identity, static (c, t) => c.Sample(t));
            RejectSample(count, invalid, Color.White, static (c, t) => c.Sample(t));
            RejectSample(count, invalid, "on", static (c, t) => c.SampleStep(t));
        }
    }

    private static void RejectSample<T>(int count, float time, T value, Func<Curve<T>, float, T?> sample)
    {
        var curve = new Curve<T>(
            Enumerable.Range(0, count).Select(i => new CurveKey<T>(i, value)),
            CurveInterpolation.Step
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => sample(curve, time));
        Assert.Throws<ArgumentOutOfRangeException>(() => curve.FindSegment(time));
        Assert.Throws<ArgumentOutOfRangeException>(() => curve.SampleStep(time));
    }

    [Fact]
    public void KeysCannotBeChangedAfterValidation()
    {
        var input = new[] { new CurveKey<float>(0f, 0f), new(1f, 10f) };
        var curve = new Curve<float>(input, CurveInterpolation.Linear);
        input[1] = new(0f, float.NaN);
        Assert.Throws<NotSupportedException>(() => ((IList<CurveKey<float>>)curve.Keys)[1] = input[1]);
        Assert.Equal(5f, curve.Sample(0.5f));
    }

    [Theory]
    [InlineData(0.5f, 5f)]
    [InlineData(1.5f, 10f)]
    [InlineData(2.5f, 5f)]
    [InlineData(-1f, 0f)]
    [InlineData(4f, 0f)]
    public void ScalarResponseCurveInterpolatesRisingFlatAndFallingSegments(float time, float expected)
    {
        var curve = new Curve<float>(
            new[] { new CurveKey<float>(0f, 0f), new(1f, 10f), new(2f, 10f), new(3f, 0f) },
            CurveInterpolation.Linear
        );
        Assert.Equal(expected, curve.Sample(time));
    }

    [Fact]
    public void CubicSamplingPreservesKeysAndCatmullRomInterior()
    {
        var curve = new Curve<float>(
            new[] { new CurveKey<float>(0f, 0f), new(1f, 1f), new(2f, 0f), new(3f, 0f) },
            CurveInterpolation.CubicSpline
        );
        Assert.Equal(0.5625f, curve.Sample(1.5f));
        foreach (var key in curve.Keys)
            Assert.Equal(key.Value, curve.Sample(key.Time));
        Assert.Equal(0f, curve.Sample(-1f));
        Assert.Equal(0f, curve.Sample(4f));
    }

    [Fact]
    public void RejectsUnknownInterpolationMode()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new Curve<float>(Array.Empty<CurveKey<float>>(), (CurveInterpolation)255)
        );
    }
}
