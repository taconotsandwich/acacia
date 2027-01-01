using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras2D;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

public class CameraState2DTests
{
    private static CameraState2D SampleA() =>
        new()
        {
            Position = new Vector2(0f, 0f),
            Rotation = 0f,
            Zoom = 1f,
            ClearColor = Color.Black,
        };

    private static CameraState2D SampleB() =>
        new()
        {
            Position = new Vector2(10f, -20f),
            Rotation = MathF.PI,
            Zoom = 3f,
            ClearColor = new Color(0.2f, 0.4f, 0.6f, 1f),
        };

    [Fact]
    public void Default_MatchesCamera2DDefaults()
    {
        var d = CameraState2D.Default;
        Assert.Equal(Vector2.Zero, d.Position);
        Assert.Equal(0f, d.Rotation);
        Assert.Equal(1f, d.Zoom);
        Assert.Equal(Color.Black, d.ClearColor);
        Assert.Equal(d, default);
        Assert.Equal(d, new CameraState2D { Zoom = 1f, ClearColor = Color.Black });
    }

    [Fact]
    public void Lerp_AtHalf_InterpolatesPositionZoomAndBackground()
    {
        var r = CameraState2D.Lerp(SampleA(), SampleB(), 0.5f);

        Assert.Equal(new Vector2(5f, -10f), r.Position);
        Assert.Equal(2f, r.Zoom, 4);
        Assert.Equal(new Color(0.1f, 0.2f, 0.3f, 1f), r.ClearColor);
    }

    [Fact]
    public void Lerp_Rotation_UsesShortestArc()
    {
        float deg170 = 170f * MathF.PI / 180f;
        float degMinus170 = -170f * MathF.PI / 180f;

        var a = SampleA();
        a.Rotation = deg170;

        var b = SampleB();
        b.Rotation = degMinus170;

        var r = CameraState2D.Lerp(a, b, 0.5f);

        Assert.Equal(MathF.PI, MathF.Abs(r.Rotation), 4);
    }

    [Fact]
    public void Lerp_AllowsFiniteOvershootProgress()
    {
        var r = CameraState2D.Lerp(SampleA(), SampleB(), 1.01f);

        Assert.True(r.Position.X > SampleB().Position.X);
        Assert.True(r.Zoom > SampleB().Zoom);
    }

    [Fact]
    public void Lerp_ClearColorHoldsTheEndColorWhenProgressOvershoots()
    {
        Assert.Equal(SampleB().ClearColor, CameraState2D.Lerp(SampleA(), SampleB(), 1.5f).ClearColor);
        Assert.Equal(SampleA().ClearColor, CameraState2D.Lerp(SampleA(), SampleB(), -0.5f).ClearColor);
    }

    [Fact]
    public void Lerp_SaturatesZoomOvershootToValidPositiveRange()
    {
        float minPositive = BitConverter.UInt32BitsToSingle(0x0080_0000u);

        CameraState2D low = SampleA();
        low.Zoom = 0.5f;
        CameraState2D high = SampleB();
        high.Zoom = 10f;

        CameraState2D underLow = CameraState2D.Lerp(low, high, -0.2f);
        Assert.Equal(minPositive, underLow.Zoom);
        CinemachineGuards.RequireCameraState2D(underLow, nameof(underLow));

        CameraState2D underHigh = CameraState2D.Lerp(high, low, 1.2f);
        Assert.Equal(minPositive, underHigh.Zoom);
        CinemachineGuards.RequireCameraState2D(underHigh, nameof(underHigh));

        CameraState2D huge = high;
        huge.Zoom = float.MaxValue;
        huge.Position = new Vector2(float.MaxValue, -float.MaxValue);
        CameraState2D overflow = CameraState2D.Lerp(low, huge, 2.0f);
        Assert.Equal(float.MaxValue, overflow.Zoom);
        CinemachineGuards.RequireCameraState2D(overflow, nameof(overflow));
    }
}
