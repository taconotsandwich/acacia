using System;
using System.Numerics;
using Acacia.Engine.Cinemachine;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

public class CameraState2DTests
{
    private static CameraState2D SampleA() => new()
    {
        Position = new Vector2(0f, 0f),
        Rotation = 0f,
        Zoom = 1f,
        Background = new Vector4(0f, 0f, 0f, 1f),
        PositionDamping = new Vector2(1f, 1f),
        RotationDamping = 0f,
        RawPosition = new Vector2(0f, 0f),
        RawRotation = 0f,
    };

    private static CameraState2D SampleB() => new()
    {
        Position = new Vector2(10f, -20f),
        Rotation = MathF.PI,
        Zoom = 3f,
        Background = new Vector4(0.2f, 0.4f, 0.6f, 1f),
        PositionDamping = new Vector2(3f, 5f),
        RotationDamping = 2f,
        RawPosition = new Vector2(2f, 4f),
        RawRotation = MathF.PI,
    };

    [Fact]
    public void Default_MatchesCamera2DDefaults()
    {
        var d = CameraState2D.Default;
        Assert.Equal(Vector2.Zero, d.Position);
        Assert.Equal(0f, d.Rotation);
        Assert.Equal(1f, d.Zoom);
        Assert.Equal(new Vector4(0f, 0f, 0f, 1f), d.Background);
    }

    [Fact]
    public void Lerp_AtHalf_InterpolatesPositionZoomAndBackground()
    {
        var r = CameraState2D.Lerp(SampleA(), SampleB(), 0.5f);

        Assert.Equal(new Vector2(5f, -10f), r.Position);
        Assert.Equal(2f, r.Zoom, 4);
        Assert.Equal(new Vector4(0.1f, 0.2f, 0.3f, 1f), r.Background);
        Assert.Equal(new Vector2(2f, 3f), r.PositionDamping);
        Assert.Equal(1f, r.RotationDamping, 4);
        Assert.Equal(new Vector2(1f, 2f), r.RawPosition);
    }

    [Fact]
    public void Lerp_Rotation_UsesShortestArc()
    {
        float deg170 = 170f * MathF.PI / 180f;
        float degMinus170 = -170f * MathF.PI / 180f;

        var a = SampleA();
        a.Rotation = deg170;
        a.RawRotation = deg170;

        var b = SampleB();
        b.Rotation = degMinus170;
        b.RawRotation = degMinus170;

        var r = CameraState2D.Lerp(a, b, 0.5f);

        Assert.Equal(MathF.PI, MathF.Abs(r.Rotation), 4);
        Assert.Equal(MathF.PI, MathF.Abs(r.RawRotation), 4);
    }
}
