using System.Numerics;
using System.Text;
using System.Text.Json;
using Acacia.Engine.Curves;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Weighted Hermite handles on <see cref="CurveKey{T}"/>, matching
/// <c>crates/acacia-curve/src/tests/weights.rs</c>.
/// </summary>
public class CurveWeightTests
{
    private const float Tol = 1e-5f;

    /// <summary>A flat rise from 0 at time 0 to 1 at time 1 whose handles reach the weights.</summary>
    private static Curve<float> FlatRise(float? outWeight, float? inWeight) =>
        new(
            new[]
            {
                CurveKey<float>.Hermite(0f, 0f, 0f, 0f) with
                {
                    OutWeight = outWeight,
                },
                CurveKey<float>.Hermite(1f, 1f, 0f, 0f) with
                {
                    InWeight = inWeight,
                },
            },
            CurveInterpolation.CubicHermite
        );

    [Fact]
    public void WeightsOfAThird_SampleAsThePlainHermite()
    {
        var plain = FlatRise(null, null);
        var weighted = FlatRise(1f / 3f, 1f / 3f);
        for (int i = 0; i <= 20; i++)
        {
            float time = i / 20f;
            Assert.Equal(plain.Sample(time), weighted.Sample(time), 1e-6f);
        }
    }

    [Fact]
    public void HeavyHandles_MoveWhereTheSegmentReachesItsMiddle()
    {
        Assert.Equal(0.5f, FlatRise(0.9f, 0.1f).Sample(0.8f), Tol);
        Assert.Equal(0.896f, FlatRise(null, null).Sample(0.8f), Tol);
    }

    [Fact]
    public void WeightedVectors_ShapeEveryLaneAsTheirScalar()
    {
        var scalar = new Curve<float>(
            new[]
            {
                CurveKey<float>.Weighted(0f, 0f, 0f, 2f, 0f, 0.8f),
                CurveKey<float>.Weighted(1f, 1f, -1f, 0f, 0.1f, 0f),
            },
            CurveInterpolation.CubicHermite
        );
        var vector = new Curve<Vector3>(
            new[]
            {
                CurveKey<Vector3>.Weighted(0f, Vector3.Zero, Vector3.Zero, new Vector3(2f), 0f, 0.8f),
                CurveKey<Vector3>.Weighted(1f, Vector3.One, new Vector3(-1f), Vector3.Zero, 0.1f, 0f),
            },
            CurveInterpolation.CubicHermite
        );
        foreach (float time in new[] { 0.2f, 0.5f, 0.8f })
            Assert.Equal(new Vector3(scalar.Sample(time)), vector.Sample(time));
    }

    [Theory]
    [InlineData(-0.1f)]
    [InlineData(1.5f)]
    [InlineData(float.NaN)]
    public void WeightsOutsideTheSegment_AreRefused(float weight)
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => FlatRise(weight, null));
        Assert.Throws<ArgumentOutOfRangeException>(() => FlatRise(null, weight));
    }

    [Fact]
    public void Weights_TellKeysApart()
    {
        var plain = CurveKey<float>.Hermite(0f, 1f, 2f, 3f);
        var weighted = plain with { OutWeight = 0.5f };
        Assert.NotEqual(plain, weighted);
        Assert.Equal(weighted, CurveKey<float>.Hermite(0f, 1f, 2f, 3f) with { OutWeight = 0.5f });
        Assert.Equal(weighted.GetHashCode(), (plain with { OutWeight = 0.5f }).GetHashCode());
    }

    [Fact]
    public void ScalarJson_CarriesWeightsAndLeavesOutUnsetOnes()
    {
        var curve = Curve<float>.CreateNormalized(
            new[]
            {
                CurveKey<float>.Hermite(0f, 0f, 0f, 0f) with
                {
                    OutWeight = 0.25f,
                },
                CurveKey<float>.Hermite(1f, 1f, 0f, 0f),
            },
            CurveInterpolation.CubicHermite
        );
        string written = WriteJson(curve);
        Assert.Contains("\"out_weight\":0.25", written);
        Assert.DoesNotContain("in_weight", written);

        using var document = JsonDocument.Parse(written);
        var read = Curve<float>.ReadScalarJson(document.RootElement);
        Assert.Equal(curve.Keys, read.Keys);
    }

    private static string WriteJson(Curve<float> curve)
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
            Curve<float>.WriteScalarJson(curve, writer);
        return Encoding.UTF8.GetString(stream.ToArray());
    }
}
