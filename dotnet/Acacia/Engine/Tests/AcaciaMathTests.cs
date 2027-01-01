using System.Globalization;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public class AcaciaMathTests
{
    /// <summary>
    /// The rows the Rust <c>acacia_core::acacia_math</c> tests check too, so both languages give one answer.
    /// </summary>
    [Fact]
    public void EverySharedRowMatches()
    {
        string path = SerializationFixtures.RepositoryPath("testdata/mathematics/scalar_helpers.tsv");
        int rows = 0;
        foreach (string line in File.ReadAllLines(path))
        {
            if (line.Length == 0 || line.StartsWith('#'))
                continue;
            string[] columns = line.Split('\t');
            Assert.Equal(3, columns.Length);
            float[] actual = Evaluate(columns[0], Numbers(columns[1]));
            float[] expected = Numbers(columns[2]);
            Assert.Equal(expected.Length, actual.Length);
            for (int i = 0; i < expected.Length; i++)
            {
                float tolerance = 1e-5f * MathF.Max(MathF.Abs(expected[i]), 1f);
                Assert.True(MathF.Abs(actual[i] - expected[i]) <= tolerance, $"{line}: got {actual[i]}");
            }
            rows++;
        }
        Assert.Equal(59, rows);
    }

    private static float[] Numbers(string column) =>
        column.Split(' ').Select(n => float.Parse(n, CultureInfo.InvariantCulture)).ToArray();

    private static float[] Evaluate(string helper, float[] a)
    {
        switch (helper)
        {
            case "lerp":
                return [AcaciaMath.Lerp(a[0], a[1], a[2])];
            case "lerp_unclamped":
                return [AcaciaMath.LerpUnclamped(a[0], a[1], a[2])];
            case "move_towards":
                return [AcaciaMath.MoveTowards(a[0], a[1], a[2])];
            case "repeat":
                return [AcaciaMath.Repeat(a[0], a[1])];
            case "inverse_lerp":
                return [AcaciaMath.InverseLerp(a[0], a[1], a[2])];
            case "remap":
                return [AcaciaMath.Remap(a[0], a[1], a[2], a[3], a[4])];
            case "smooth_step":
                return [AcaciaMath.SmoothStep(a[0], a[1], a[2])];
            case "smooth_damp":
                float velocity = a[2];
                float result = AcaciaMath.SmoothDamp(a[0], a[1], ref velocity, a[3], a[4], a[5]);
                return [result, velocity];
            case "delta_angle":
                return [AcaciaMath.DeltaAngle(a[0], a[1])];
            case "lerp_angle":
                return [AcaciaMath.LerpAngle(a[0], a[1], a[2])];
            case "move_towards_angle":
                return [AcaciaMath.MoveTowardsAngle(a[0], a[1], a[2])];
            case "ping_pong":
                return [AcaciaMath.PingPong(a[0], a[1])];
            case "approximately":
                return [AcaciaMath.Approximately(a[0], a[1]) ? 1f : 0f];
            default:
                throw new InvalidOperationException($"No scalar helper named {helper}.");
        }
    }

    [Fact]
    public void Lerp_Clamped()
    {
        Assert.Equal(5f, AcaciaMath.Lerp(0f, 10f, 0.5f));
        Assert.Equal(0f, AcaciaMath.Lerp(0f, 10f, -1f));
        Assert.Equal(10f, AcaciaMath.Lerp(0f, 10f, 2f));
    }

    [Fact]
    public void InverseLerp_HandlesZeroRange()
    {
        Assert.Equal(0f, AcaciaMath.InverseLerp(5f, 5f, 5f));
        Assert.Equal(0f, AcaciaMath.InverseLerp(5f, 5f, 99f));
        Assert.Equal(0.25f, AcaciaMath.InverseLerp(0f, 4f, 1f));
    }

    [Fact]
    public void LerpUnclamped_Unbounded()
    {
        Assert.Equal(-10f, AcaciaMath.LerpUnclamped(0f, 10f, -1f));
        Assert.Equal(20f, AcaciaMath.LerpUnclamped(0f, 10f, 2f));
    }

    [Fact]
    public void Remap_BasicCase()
    {
        Assert.Equal(50f, AcaciaMath.Remap(0f, 10f, 0f, 100f, 5f));
        Assert.Equal(0f, AcaciaMath.Remap(0f, 10f, 0f, 100f, 0f));
        Assert.Equal(100f, AcaciaMath.Remap(0f, 10f, 0f, 100f, 10f));
    }

    [Fact]
    public void SmoothStep_InterpolatesFromToWithEasedEnds()
    {
        Assert.Equal(10f, AcaciaMath.SmoothStep(10f, 20f, 0f));
        Assert.Equal(15f, AcaciaMath.SmoothStep(10f, 20f, 0.5f));
        Assert.Equal(20f, AcaciaMath.SmoothStep(10f, 20f, 1f));
        Assert.Equal(11.5625f, AcaciaMath.SmoothStep(10f, 20f, 0.25f));
        Assert.Equal(10f, AcaciaMath.SmoothStep(10f, 20f, -1f));
        Assert.Equal(20f, AcaciaMath.SmoothStep(10f, 20f, 2f));
        Assert.Equal(5f, AcaciaMath.SmoothStep(10f, 0f, 0.5f));
    }

    [Fact]
    public void DeltaAngle_TakesTheShortWayInRadians()
    {
        Assert.Equal(0.5f, AcaciaMath.DeltaAngle(0f, 0.5f), 5);
        Assert.Equal(-0.5f, AcaciaMath.DeltaAngle(0.5f, 0f), 5);
        Assert.Equal(-0.5f, AcaciaMath.DeltaAngle(0.25f, 2f * MathF.PI - 0.25f), 5);
        Assert.Equal(0.5f, AcaciaMath.DeltaAngle(2f * MathF.PI - 0.25f, 0.25f), 5);
        Assert.Equal(MathF.PI, AcaciaMath.DeltaAngle(0f, MathF.PI), 5);
        Assert.Equal(0f, AcaciaMath.DeltaAngle(1f, 1f + 4f * MathF.PI), 4);
    }

    [Fact]
    public void LerpAngle_WrapsAcrossTwoPi()
    {
        float start = 2f * MathF.PI - 0.25f;
        Assert.Equal(start + 0.25f, AcaciaMath.LerpAngle(start, 0.25f, 0.5f), 5);
        Assert.Equal(start + 0.5f, AcaciaMath.LerpAngle(start, 0.25f, 2f), 5);
        Assert.Equal(start, AcaciaMath.LerpAngle(start, 0.25f, -1f), 5);
    }

    [Fact]
    public void MoveTowardsAngle_StepsTheShortWayByAtMostMaxDelta()
    {
        float start = 0.25f;
        Assert.Equal(0.05f, AcaciaMath.MoveTowardsAngle(start, 2f * MathF.PI - 0.25f, 0.2f), 5);
        Assert.Equal(-0.25f, AcaciaMath.MoveTowardsAngle(start, 2f * MathF.PI - 0.25f, 1f), 5);
        Assert.Equal(0.45f, AcaciaMath.MoveTowardsAngle(start, 1f, 0.2f), 5);
    }
}
