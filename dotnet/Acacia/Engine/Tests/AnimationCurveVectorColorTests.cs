using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Sampling for the managed-only curve value types. Vector2 and Vector4 curves must agree
/// with the Rust-parity scalar sampler on every component; Color curves interpolate RGB in
/// linear light, keep alpha as authored, and stay inside the range <see cref="Color"/> accepts.
/// </summary>
public class AnimationCurveVectorColorTests
{
    private const float Tol = 1e-5f;
    private static readonly float[] SampleTimes = { -1f, 0f, 0.25f, 0.5f, 1f, 1.3f, 2f, 2.75f, 3f, 4f };

    private static readonly Vector4[] Values =
    {
        new(0f, 1f, -2f, 4f), new(3f, -1f, 0.5f, 4f), new(-2f, 2f, 7f, 0f), new(1f, 1f, 1f, -3f),
    };

    private static Keyframe<T> Kf<T>(float time, T value) => new(time, value);

    private static AnimationCurve<T> Curve<T>(InterpolationMode mode, Func<Vector4, T> select) =>
        new(Values.Select((value, i) => Kf((float)i, select(value))), mode);

    // ---------------------------------------------------------------------
    // Vector2 / Vector4
    // ---------------------------------------------------------------------

    [Theory]
    [InlineData(InterpolationMode.Step)]
    [InlineData(InterpolationMode.Linear)]
    [InlineData(InterpolationMode.CubicSpline)]
    public void SampleVec2_MatchesScalarSamplerPerComponent(InterpolationMode mode)
    {
        var curve = Curve(mode, v => new Vector2(v.X, v.Y));
        var x = Curve(mode, v => v.X);
        var y = Curve(mode, v => v.Y);

        foreach (float t in SampleTimes)
        {
            Vector2 sampled = curve.Sample(t);
            Assert.Equal(x.Sample(t), sampled.X, Tol);
            Assert.Equal(y.Sample(t), sampled.Y, Tol);
        }
    }

    [Theory]
    [InlineData(InterpolationMode.Step)]
    [InlineData(InterpolationMode.Linear)]
    [InlineData(InterpolationMode.CubicSpline)]
    public void SampleVec4_MatchesScalarSamplerPerComponent(InterpolationMode mode)
    {
        var curve = Curve(mode, v => v);
        var x = Curve(mode, v => v.X);
        var y = Curve(mode, v => v.Y);
        var z = Curve(mode, v => v.Z);
        var w = Curve(mode, v => v.W);

        foreach (float t in SampleTimes)
        {
            Vector4 sampled = curve.Sample(t);
            Assert.Equal(x.Sample(t), sampled.X, Tol);
            Assert.Equal(y.Sample(t), sampled.Y, Tol);
            Assert.Equal(z.Sample(t), sampled.Z, Tol);
            Assert.Equal(w.Sample(t), sampled.W, Tol);
        }
    }

    [Fact]
    public void SampleVectors_EmptyAndSingleKeyframeCurves()
    {
        var empty2 = new AnimationCurve<Vector2>(Array.Empty<Keyframe<Vector2>>(), InterpolationMode.Linear);
        var empty4 = new AnimationCurve<Vector4>(Array.Empty<Keyframe<Vector4>>(), InterpolationMode.Linear);
        Assert.Equal(Vector2.Zero, empty2.Sample(1f));
        Assert.Equal(Vector4.Zero, empty4.Sample(1f));

        var single2 = new AnimationCurve<Vector2>(new[] { Kf(0f, new Vector2(1f, 2f)) }, InterpolationMode.CubicSpline);
        var single4 = new AnimationCurve<Vector4>(new[] { Kf(0f, Values[2]) }, InterpolationMode.CubicSpline);
        Assert.Equal(new Vector2(1f, 2f), single2.Sample(5f));
        Assert.Equal(Values[2], single4.Sample(5f));
    }

    // ---------------------------------------------------------------------
    // Color
    // ---------------------------------------------------------------------

    [Fact]
    public void SampleColor_Step_HoldsEachKeyframeColorUnchanged()
    {
        var a = new Color(0.2f, 0.4f, 0.6f, 0.8f);
        var b = new Color(0.9f, 0.1f, 0.3f, 0.5f);
        var curve = new AnimationCurve<Color>(new[] { Kf(0f, a), Kf(1f, b), Kf(2f, a) }, InterpolationMode.Step);

        Assert.Equal(a, curve.Sample(0.99f));
        Assert.Equal(b, curve.Sample(1.5f));
        Assert.Equal(a, curve.Sample(2f));   // at/past the last keyframe step holds the last one
    }

    [Fact]
    public void SampleColor_Linear_InterpolatesRgbInLinearLightAndAlphaAsAuthored()
    {
        var curve = new AnimationCurve<Color>(
            new[] { Kf(0f, new Color(0f, 0f, 0f, 0f)), Kf(1f, new Color(1f, 1f, 1f, 1f)) },
            InterpolationMode.Linear);

        // Linear-light midpoint of black and white is sRGB 0.735357, not the naive 0.5.
        AssertColor(0.735357f, 0.735357f, 0.735357f, 0.5f, curve.Sample(0.5f));
        AssertColor(0f, 0f, 0f, 0f, curve.Sample(0f));
        AssertColor(1f, 1f, 1f, 1f, curve.Sample(1f));
    }

    [Fact]
    public void SampleColor_LinearAtKeyframes_ReturnsKeyframeColors()
    {
        var a = new Color(0.2f, 0.4f, 0.6f, 0.8f);
        var b = new Color(0.9f, 0.1f, 0.3f, 0.5f);
        var curve = new AnimationCurve<Color>(new[] { Kf(0f, a), Kf(1f, b) }, InterpolationMode.Linear);

        AssertColor(a.R, a.G, a.B, a.A, curve.Sample(0f));
        AssertColor(b.R, b.G, b.B, b.A, curve.Sample(1f));
        // Channel by channel in linear light; a naive sRGB lerp would give (0.55, 0.25, 0.45).
        AssertColor(0.672824f, 0.296352f, 0.479885f, 0.65f, curve.Sample(0.5f));
    }

    [Fact]
    public void SampleColor_CubicSpline_UsesCatmullRomInLinearLight()
    {
        var curve = new AnimationCurve<Color>(
            new[] { Kf(0f, Color.Black), Kf(1f, Color.White) },
            InterpolationMode.CubicSpline);

        // Catmull-Rom with clamped neighbours puts t = 0.25 at linear 0.203125 (lerp would be
        // 0.25), which encodes to sRGB 0.488026.
        AssertColor(0.488026f, 0.488026f, 0.488026f, 1f, curve.Sample(0.25f));
    }

    [Fact]
    public void SampleColor_CubicOvershoot_ClampsIntoTheColorRange()
    {
        var low = new Color(0f, 1f, 0f, 0f);
        var high = new Color(1f, 0f, 1f, 1f);
        var curve = new AnimationCurve<Color>(
            new[] { Kf(0f, low), Kf(1f, high), Kf(2f, high), Kf(3f, low) },
            InterpolationMode.CubicSpline);

        // Unclamped, the middle segment peaks at 1.125 and dips to -0.125, which Color rejects.
        AssertColor(1f, 0f, 1f, 1f, curve.Sample(1.5f));
    }

    [Fact]
    public void SampleColor_EmptyAndSingleKeyframeCurves()
    {
        var empty = new AnimationCurve<Color>(Array.Empty<Keyframe<Color>>(), InterpolationMode.Linear);
        Assert.Equal(Color.Clear, empty.Sample(1f));

        var only = new Color(0.3f, 0.5f, 0.7f, 0.9f);
        var single = new AnimationCurve<Color>(new[] { Kf(0f, only) }, InterpolationMode.CubicSpline);
        Assert.Equal(only, single.Sample(5f));
    }

    private static void AssertColor(float r, float g, float b, float a, Color actual)
    {
        Assert.Equal(r, actual.R, Tol);
        Assert.Equal(g, actual.G, Tol);
        Assert.Equal(b, actual.B, Tol);
        Assert.Equal(a, actual.A, Tol);
    }
}
