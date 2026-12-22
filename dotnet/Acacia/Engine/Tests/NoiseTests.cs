using System.Globalization;
using System.Numerics;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public class NoiseTests
{
    /// <summary>
    /// Replays <c>testdata/mathematics/noise.tsv</c>, which the Rust tests of <c>acacia_core::Noise</c>
    /// replay too, so both languages sample the same field bit for bit.
    /// </summary>
    [Fact]
    public void Samples_MatchThePinnedValuesSharedWithRust()
    {
        int checkedSamples = 0;
        foreach (string line in File.ReadLines(SerializationFixtures.RepositoryPath("testdata/mathematics/noise.tsv")))
        {
            if (line.Length == 0 || line.StartsWith('#'))
                continue;
            string[] columns = line.Split('\t');
            float[] point = columns[1]
                .Split(',')
                .Select(part => float.Parse(part, CultureInfo.InvariantCulture))
                .ToArray();
            int octaves = int.Parse(columns[2], CultureInfo.InvariantCulture);
            uint seed = uint.Parse(columns[3], NumberStyles.HexNumber, CultureInfo.InvariantCulture);
            float value = columns[0] switch
            {
                "value_2d" => Noise.Value2D(new Vector2(point[0], point[1]), seed),
                "value_3d" => Noise.Value3D(new Vector3(point[0], point[1], point[2]), seed),
                "fbm_2d" => Noise.Fbm2D(new Vector2(point[0], point[1]), octaves, seed),
                "fbm_3d" => Noise.Fbm3D(new Vector3(point[0], point[1], point[2]), octaves, seed),
                _ => throw new InvalidDataException($"unknown function `{columns[0]}` in noise.tsv"),
            };
            Assert.Equal(
                columns[4],
                BitConverter.SingleToUInt32Bits(value).ToString("x8", CultureInfo.InvariantCulture)
            );
            checkedSamples++;
        }

        Assert.True(checkedSamples > 0);
    }

    [Fact]
    public void Values_StayInTheSignedUnitRange()
    {
        for (int step = 0; step < 2000; step++)
        {
            float t = step * 0.173f - 150f;
            foreach (
                float value in new[]
                {
                    Noise.Value2D(new Vector2(t, -0.7f * t), 3),
                    Noise.Value3D(new Vector3(t, 0.3f * t, -t), 3),
                    Noise.Fbm2D(new Vector2(-t, t), 5, 9),
                    Noise.Fbm3D(new Vector3(t, t, 0.5f * t), 5, 9),
                }
            )
            {
                Assert.InRange(value, -1f, 1f);
                Assert.NotEqual(1f, value);
            }
        }
    }

    [Fact]
    public void Fbm_ClampsItsOctaveCount()
    {
        var point = new Vector2(0.6f, 0.2f);
        Assert.Equal(Noise.Fbm2D(point, 1, 2), Noise.Fbm2D(point, -3, 2));
        Assert.Equal(Noise.Value2D(point, 2), Noise.Fbm2D(point, 1, 2));
        var point3 = new Vector3(0.6f, 0.2f, 1.5f);
        Assert.Equal(Noise.Fbm3D(point3, 8, 2), Noise.Fbm3D(point3, 40, 2));
        Assert.NotEqual(Noise.Fbm3D(point3, 7, 2), Noise.Fbm3D(point3, 8, 2));
    }

    [Fact]
    public void Seeds_GiveDifferentFields()
    {
        var point = new Vector3(0.37f, 1.91f, -2.4f);
        Assert.NotEqual(Noise.Value3D(point, 0), Noise.Value3D(point, 1));
        Assert.NotEqual(
            Noise.Fbm2D(new Vector2(point.X, point.Y), 4, 0),
            Noise.Fbm2D(new Vector2(point.X, point.Y), 4, 1)
        );
    }
}
