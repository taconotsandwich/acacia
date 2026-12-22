using System.Globalization;
using System.Numerics;
using Xunit;
using AcaciaRandom = Acacia.Engine.Mathematics.Random;

namespace Acacia.Engine.Tests;

public class RandomTests
{
    /// <summary>
    /// Replays <c>testdata/mathematics/random.tsv</c>, which the Rust tests of <c>acacia_core::Random</c>
    /// replay too, so both languages draw the same sequence bit for bit.
    /// </summary>
    [Fact]
    public void Draws_MatchThePinnedSequenceSharedWithRust()
    {
        AcaciaRandom? random = null;
        int checkedDraws = 0;
        foreach (string line in File.ReadLines(SerializationFixtures.RepositoryPath("testdata/mathematics/random.tsv")))
        {
            if (line.Length == 0 || line.StartsWith('#'))
                continue;
            string[] columns = line.Split('\t');
            if (columns[0] == "seed")
            {
                random = new AcaciaRandom(
                    ulong.Parse(columns[1], NumberStyles.HexNumber, CultureInfo.InvariantCulture)
                );
                continue;
            }

            Assert.NotNull(random);
            Assert.Equal(columns[2], Draw(random, columns[0], columns[1]));
            checkedDraws++;
        }

        Assert.True(checkedDraws > 0);
    }

    [Fact]
    public void NextU64_IsTheSplitMix64Stream()
    {
        var random = new AcaciaRandom(0);
        Assert.Equal(0xE220_A839_7B1D_CDAFUL, random.NextU64());
        Assert.Equal(0x6E78_9E6A_A1B9_65F4UL, random.NextU64());
        Assert.Equal(unchecked(0x9E37_79B9_7F4A_7C15UL * 2), random.State);
    }

    [Fact]
    public void State_RepeatsTheSequence()
    {
        var random = new AcaciaRandom(42);
        random.NextU64();
        ulong state = random.State;
        ulong[] expected = [random.NextU64(), random.NextU64()];
        random.State = state;
        Assert.Equal(expected, new[] { random.NextU64(), random.NextU64() });
    }

    [Fact]
    public void ValueAndRange_StayInTheirHalfOpenRanges()
    {
        var random = new AcaciaRandom(7);
        for (int i = 0; i < 1000; i++)
        {
            float value = random.Value();
            Assert.InRange(value, 0f, 1f);
            Assert.NotEqual(1f, value);
            float ranged = random.Range(-2f, 3f);
            Assert.InRange(ranged, -2f, 3f);
            Assert.NotEqual(3f, ranged);
            Assert.InRange(random.Range(-3, 4), -3, 3);
        }
    }

    [Fact]
    public void RangeInt_ReachesBothEndsAndHandlesEmptyAndFullSpans()
    {
        var random = new AcaciaRandom(1);
        bool[] seen = new bool[3];
        for (int i = 0; i < 200; i++)
            seen[random.Range(5, 8) - 5] = true;
        Assert.Equal([true, true, true], seen);
        Assert.Equal(4, random.Range(4, 4));
        Assert.Equal(9, random.Range(9, 2));
        Assert.True(random.Range(int.MinValue, int.MaxValue) < int.MaxValue);
    }

    [Fact]
    public void CircleSphereAndRotationDraws_RespectTheirLengths()
    {
        var random = new AcaciaRandom(99);
        for (int i = 0; i < 200; i++)
        {
            Assert.True(random.InsideUnitCircle().Length() <= 1f);
            Assert.InRange(random.OnUnitCircle().Length(), 1f - 1e-6f, 1f + 1e-6f);
            Assert.True(random.InsideUnitSphere().Length() <= 1f);
            Assert.InRange(random.OnUnitSphere().Length(), 1f - 1e-6f, 1f + 1e-6f);
            Assert.InRange(random.Rotation().Length(), 1f - 1e-6f, 1f + 1e-6f);
        }
    }

    private static string Draw(AcaciaRandom random, string name, string arguments)
    {
        string[] numbers = arguments.Split(',', StringSplitOptions.RemoveEmptyEntries);
        return name switch
        {
            "next_u64" => random.NextU64().ToString("x16", CultureInfo.InvariantCulture),
            "next_u32" => random.NextU32().ToString("x8", CultureInfo.InvariantCulture),
            "value" => Bits(random.Value()),
            "range" => Bits(random.Range(Number(numbers[0]), Number(numbers[1]))),
            "range_int" => random
                .Range(
                    int.Parse(numbers[0], CultureInfo.InvariantCulture),
                    int.Parse(numbers[1], CultureInfo.InvariantCulture)
                )
                .ToString(CultureInfo.InvariantCulture),
            "inside_unit_circle" => Bits(random.InsideUnitCircle()),
            "on_unit_circle" => Bits(random.OnUnitCircle()),
            "inside_unit_sphere" => Bits(random.InsideUnitSphere()),
            "on_unit_sphere" => Bits(random.OnUnitSphere()),
            "rotation" => Bits(random.Rotation()),
            "state" => random.State.ToString("x16", CultureInfo.InvariantCulture),
            _ => throw new InvalidDataException($"unknown draw `{name}` in random.tsv"),
        };
    }

    private static float Number(string text) => float.Parse(text, CultureInfo.InvariantCulture);

    private static string Bits(params float[] values) =>
        string.Join(
            ',',
            values.Select(value => BitConverter.SingleToUInt32Bits(value).ToString("x8", CultureInfo.InvariantCulture))
        );

    private static string Bits(Vector2 value) => Bits(value.X, value.Y);

    private static string Bits(Vector3 value) => Bits(value.X, value.Y, value.Z);

    private static string Bits(Quaternion value) => Bits(value.X, value.Y, value.Z, value.W);
}
