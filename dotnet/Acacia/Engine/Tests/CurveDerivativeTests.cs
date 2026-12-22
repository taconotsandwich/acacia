using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Derivative sampling and stepped color gradients on <see cref="Curve{T}"/>, matching
/// <c>crates/acacia-curve/src/tests/derivative.rs</c>.
/// </summary>
public class CurveDerivativeTests
{
    private const float Tol = 1e-5f;

    /// <summary>The line <c>2 * t</c> keyed at <c>t = 0</c> and <c>t = 2</c>.</summary>
    private static Curve<float> Ramp(CurveExtrapolation pre, CurveExtrapolation post) =>
        new(new[] { new CurveKey<float>(0f, 0f), new CurveKey<float>(2f, 4f) }, CurveInterpolation.Linear)
        {
            PreExtrapolation = pre,
            PostExtrapolation = post,
        };

    [Fact]
    public void Ramp_ChangesAtItsSlopeInsideItsKeysAndHoldsStillPastThem()
    {
        var held = Ramp(CurveExtrapolation.Clamp, CurveExtrapolation.Clamp);
        Assert.Equal(2f, held.SampleDerivative(1f));
        Assert.Equal(0f, held.SampleDerivative(-1f));
        Assert.Equal(0f, held.SampleDerivative(3f));
    }

    [Fact]
    public void EachExtrapolation_CarriesItsSlopePastTheKeys()
    {
        Assert.Equal(2f, Ramp(CurveExtrapolation.Linear, CurveExtrapolation.Linear).SampleDerivative(9f));
        Assert.Equal(2f, Ramp(CurveExtrapolation.Loop, CurveExtrapolation.LoopWithOffset).SampleDerivative(5f));
        var bounce = Ramp(CurveExtrapolation.PingPong, CurveExtrapolation.PingPong);
        Assert.Equal(-2f, bounce.SampleDerivative(3f));
        Assert.Equal(2f, bounce.SampleDerivative(5f));
    }

    [Fact]
    public void Hermite_DerivativeMatchesTheSampledValues()
    {
        var curve = new Curve<float>(
            new[]
            {
                CurveKey<float>.Hermite(0f, 0f, 1f, 4f),
                CurveKey<float>.Weighted(1f, 2f, -1f, 0.5f, 0.2f, 0.7f),
                CurveKey<float>.Hermite(3f, 1f, 3f, -2f),
            },
            CurveInterpolation.CubicHermite
        );
        foreach (float time in new[] { 0.3f, 0.8f, 1.6f, 2.5f })
        {
            float measured = (curve.Sample(time + 1e-3f) - curve.Sample(time - 1e-3f)) / 2e-3f;
            float rate = curve.SampleDerivative(time);
            Assert.True(MathF.Abs(measured - rate) < 2e-2f * MathF.Max(1f, MathF.Abs(rate)), $"{time}");
        }
    }

    [Fact]
    public void Rotation_ReportsItsAngularVelocity()
    {
        var curve = new Curve<Quaternion>(
            new[]
            {
                new CurveKey<Quaternion>(0f, Quaternion.Identity),
                new CurveKey<Quaternion>(2f, Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI / 2f)),
            },
            CurveInterpolation.Linear
        );
        Assert.True(Vector3.Distance(new Vector3(0f, 0f, MathF.PI / 4f), curve.SampleDerivative(1f)) < Tol);
    }

    [Fact]
    public void Color_ReportsTheChangeOfItsLinearLightChannels()
    {
        var curve = new Curve<Color>(
            new[] { new CurveKey<Color>(0f, Color.Black), new CurveKey<Color>(2f, Color.Red) },
            CurveInterpolation.Linear
        );
        Assert.True(Vector4.Distance(new Vector4(0.5f, 0f, 0f, 0f), curve.SampleDerivative(0.5f)) < Tol);
        Assert.Equal(Vector4.Zero, curve.SampleDerivative(3f));
    }

    [Fact]
    public void SteppedColorCurve_IsAGradientOfBands()
    {
        var bands = new Curve<Color>(
            new[]
            {
                new CurveKey<Color>(0f, Color.Red),
                new CurveKey<Color>(0.5f, Color.Green),
                new CurveKey<Color>(1f, Color.Blue),
            },
            CurveInterpolation.Step
        );
        Assert.Equal(Color.Red, bands.Sample(0.25f));
        Assert.Equal(Color.Green, bands.Sample(0.5f));
        Assert.Equal(Color.Green, bands.Sample(0.99f));
        Assert.Equal(Color.Blue, bands.Sample(1f));
        Assert.Equal(Vector4.Zero, bands.SampleDerivative(0.25f));
    }
}
