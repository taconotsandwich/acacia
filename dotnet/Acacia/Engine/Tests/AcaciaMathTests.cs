using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public class AcaciaMathTests
{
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
