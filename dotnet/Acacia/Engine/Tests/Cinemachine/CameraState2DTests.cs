using System.Numerics;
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
            BackgroundColor = Color.Black,
        };

    private static CameraState2D SampleB() =>
        new()
        {
            Position = new Vector2(10f, -20f),
            Rotation = MathF.PI,
            Zoom = 3f,
            BackgroundColor = new Color(0.2f, 0.4f, 0.6f, 1f),
        };

    [Fact]
    public void Default_MatchesCamera2DDefaults()
    {
        var d = CameraState2D.Default;
        Assert.Equal(Vector2.Zero, d.Position);
        Assert.Equal(0f, d.Rotation);
        Assert.Equal(1f, d.Zoom);
        Assert.Equal(Color.Black, d.BackgroundColor);
    }

    [Fact]
    public void Lerp_AtHalf_InterpolatesPositionZoomAndBackground()
    {
        var r = CameraState2D.Lerp(SampleA(), SampleB(), 0.5f);

        Assert.Equal(new Vector2(5f, -10f), r.Position);
        Assert.Equal(2f, r.Zoom, 4);
        Assert.Equal(new Color(0.1f, 0.2f, 0.3f, 1f), r.BackgroundColor);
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
    public void Lerp_BackgroundColorHoldsTheEndColorWhenProgressOvershoots()
    {
        Assert.Equal(SampleB().BackgroundColor, CameraState2D.Lerp(SampleA(), SampleB(), 1.5f).BackgroundColor);
        Assert.Equal(SampleA().BackgroundColor, CameraState2D.Lerp(SampleA(), SampleB(), -0.5f).BackgroundColor);
    }
}
