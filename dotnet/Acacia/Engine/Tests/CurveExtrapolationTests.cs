using System.Numerics;
using System.Text;
using System.Text.Json;
using Acacia.Engine.Curves;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// How a <see cref="Curve{T}"/> continues before its first key and after its last, matching
/// <c>crates/acacia-curve/src/tests/extrapolation.rs</c>.
/// </summary>
public class CurveExtrapolationTests
{
    private const float Tol = 1e-5f;

    /// <summary>The line <c>2 * (t - 1)</c> keyed at <c>t = 1</c> and <c>t = 3</c>.</summary>
    private static Curve<float> Ramp(CurveExtrapolation pre, CurveExtrapolation post) =>
        new(new[] { new CurveKey<float>(1f, 0f), new CurveKey<float>(3f, 4f) }, CurveInterpolation.Linear)
        {
            PreExtrapolation = pre,
            PostExtrapolation = post,
        };

    [Fact]
    public void NewCurve_HoldsItsEndValues()
    {
        var curve = new Curve<float>(new[] { new CurveKey<float>(1f, 0f), new CurveKey<float>(3f, 4f) });
        Assert.Equal(CurveExtrapolation.Clamp, curve.PreExtrapolation);
        Assert.Equal(CurveExtrapolation.Clamp, curve.PostExtrapolation);
        Assert.Equal(0f, curve.Sample(-5f));
        Assert.Equal(4f, curve.Sample(9f));
    }

    [Fact]
    public void Loop_ReadsTheKeyedRangeAgainOnBothSides()
    {
        var curve = Ramp(CurveExtrapolation.Loop, CurveExtrapolation.Loop);
        Assert.Equal(4f, curve.Sample(3f));
        Assert.Equal(curve.Sample(2f), curve.Sample(4f));
        Assert.Equal(0f, curve.Sample(5f));
        Assert.Equal(curve.Sample(2f), curve.Sample(0f));
    }

    [Fact]
    public void PingPong_RunsEveryOtherRepeatBackwards()
    {
        var curve = Ramp(CurveExtrapolation.PingPong, CurveExtrapolation.PingPong);
        Assert.Equal(curve.Sample(1.5f), curve.Sample(4.5f));
        Assert.Equal(curve.Sample(1.5f), curve.Sample(5.5f));
        Assert.Equal(4f, curve.Sample(-1f));
    }

    [Theory]
    [InlineData(-3f)]
    [InlineData(0f)]
    [InlineData(3.5f)]
    [InlineData(8.25f)]
    public void LoopWithOffset_ClimbsByTheKeyedChangeEachRepeat(float time)
    {
        var curve = Ramp(CurveExtrapolation.LoopWithOffset, CurveExtrapolation.LoopWithOffset);
        Assert.Equal(2f * (time - 1f), curve.Sample(time), Tol);
    }

    [Fact]
    public void EachSide_FollowsItsOwnExtrapolation()
    {
        var curve = Ramp(CurveExtrapolation.Clamp, CurveExtrapolation.Linear);
        Assert.Equal(0f, curve.Sample(-4f));
        Assert.Equal(8f, curve.Sample(5f));
    }

    [Fact]
    public void Linear_FollowsTheTangentsAtTheEndKeys()
    {
        var curve = new Curve<Vector3>(
            new[]
            {
                new CurveKey<Vector3>(0f, Vector3.Zero, Vector3.Zero, Vector3.UnitX),
                new CurveKey<Vector3>(1f, Vector3.One, 3f * Vector3.UnitY, Vector3.Zero),
            },
            CurveInterpolation.CubicHermite
        )
        {
            PreExtrapolation = CurveExtrapolation.Linear,
            PostExtrapolation = CurveExtrapolation.Linear,
        };
        Assert.True(Vector3.Distance(-Vector3.UnitX, curve.Sample(-1f)) < Tol);
        Assert.True(Vector3.Distance(new Vector3(1f, 4f, 1f), curve.Sample(2f)) < Tol);
    }

    [Fact]
    public void Linear_KeepsARotationTurning()
    {
        var quarter = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI / 2f);
        var curve = new Curve<Quaternion>(
            new[] { new CurveKey<Quaternion>(0f, Quaternion.Identity), new CurveKey<Quaternion>(1f, quarter) },
            CurveInterpolation.Linear
        )
        {
            PostExtrapolation = CurveExtrapolation.Linear,
        };
        var halfTurn = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI);
        Assert.True(MathF.Abs(Quaternion.Dot(halfTurn, curve.Sample(2f))) > 1f - 1e-6f);
    }

    [Fact]
    public void SampleStep_WrapsItsTimeIntoTheKeys()
    {
        var keys = new[]
        {
            new CurveKey<string>(0f, "a"),
            new CurveKey<string>(1f, "b"),
            new CurveKey<string>(2f, "c"),
        };
        var looping = new Curve<string>(keys, CurveInterpolation.Step) { PostExtrapolation = CurveExtrapolation.Loop };
        Assert.Equal("a", looping.SampleStep(2.5f));
        Assert.Equal("b", looping.SampleStep(3.5f));
        Assert.Equal("a", looping.SampleStep(-0.5f));

        var bouncing = new Curve<string>(keys, CurveInterpolation.Step)
        {
            PreExtrapolation = CurveExtrapolation.PingPong,
            PostExtrapolation = CurveExtrapolation.PingPong,
        };
        Assert.Equal("b", bouncing.SampleStep(2.5f));
        Assert.Equal("a", bouncing.SampleStep(-0.5f));

        var line = new Curve<string>(keys, CurveInterpolation.Step) { PostExtrapolation = CurveExtrapolation.Linear };
        Assert.Equal("c", line.SampleStep(9f));
    }

    [Fact]
    public void UndefinedExtrapolation_IsRefused()
    {
        var keys = new[] { new CurveKey<float>(0f, 0f) };
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new Curve<float>(keys) { PreExtrapolation = (CurveExtrapolation)5 }
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new Curve<float>(keys) { PostExtrapolation = (CurveExtrapolation)200 }
        );
    }

    [Fact]
    public void ScalarJson_CarriesTheExtrapolationAndLeavesOutClamp()
    {
        var curve = Curve<float>.CreateNormalized(
            new[] { new CurveKey<float>(0f, 0f), new CurveKey<float>(1f, 1f) },
            CurveInterpolation.Linear
        );
        Assert.DoesNotContain("extrapolation", WriteJson(curve));

        string json = """
            {
              "interpolation": "Linear",
              "pre_extrapolation": "PingPong",
              "post_extrapolation": "LoopWithOffset",
              "keys": [{ "time": 0, "value": 0 }, { "time": 1, "value": 1 }]
            }
            """;
        using var document = JsonDocument.Parse(json);
        var read = Curve<float>.ReadScalarJson(document.RootElement);
        Assert.Equal(CurveExtrapolation.PingPong, read.PreExtrapolation);
        Assert.Equal(CurveExtrapolation.LoopWithOffset, read.PostExtrapolation);
        Assert.Equal(1.5f, read.Sample(1.5f), Tol);

        string written = WriteJson(read);
        Assert.Contains("\"pre_extrapolation\":\"PingPong\"", written);
        Assert.Contains("\"post_extrapolation\":\"LoopWithOffset\"", written);
    }

    private static string WriteJson(Curve<float> curve)
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
            Curve<float>.WriteScalarJson(curve, writer);
        return Encoding.UTF8.GetString(stream.ToArray());
    }
}
