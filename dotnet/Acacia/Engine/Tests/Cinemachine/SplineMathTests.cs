using System.Collections.Generic;
using System.Numerics;
using Acacia.Engine.Cinemachine;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

public class SplineMathTests
{
    [Fact]
    public void CatmullRom_AtZero_ReturnsP1()
    {
        var p0 = new Vector3(-1f, 0f, 0f);
        var p1 = new Vector3(0f, 0f, 0f);
        var p2 = new Vector3(1f, 1f, 0f);
        var p3 = new Vector3(2f, 0f, 0f);

        var r = SplineMath.CatmullRom(p0, p1, p2, p3, 0f);
        AssertVecClose(p1, r);
    }

    [Fact]
    public void CatmullRom_AtOne_ReturnsP2()
    {
        var p0 = new Vector3(-1f, 0f, 0f);
        var p1 = new Vector3(0f, 0f, 0f);
        var p2 = new Vector3(1f, 1f, 0f);
        var p3 = new Vector3(2f, 0f, 0f);

        var r = SplineMath.CatmullRom(p0, p1, p2, p3, 1f);
        AssertVecClose(p2, r);
    }

    [Fact]
    public void EvaluatePath_Empty_Throws()
    {
        Assert.Throws<ArgumentException>(() => SplineMath.EvaluatePath(new List<Vector3>(), 0.5f));
    }

    [Fact]
    public void EvaluatePath_SinglePoint_ReturnsThatPoint()
    {
        var p = new Vector3(3f, 4f, 5f);
        var r = SplineMath.EvaluatePath(new[] { p }, 0.5f);
        Assert.Equal(p, r);
    }

    [Fact]
    public void EvaluatePath_Endpoints_ReturnFirstAndLast()
    {
        var pts = new[]
        {
            new Vector3(0f, 0f, 0f),
            new Vector3(1f, 2f, 0f),
            new Vector3(3f, 0f, 1f),
            new Vector3(5f, 1f, 2f),
        };

        AssertVecClose(pts[0], SplineMath.EvaluatePath(pts, 0f));
        AssertVecClose(pts[^1], SplineMath.EvaluatePath(pts, 1f));
    }

    [Fact]
    public void EvaluatePath_RejectsOutOfRangeParameter()
    {
        var pts = new[]
        {
            new Vector3(0f, 0f, 0f),
            new Vector3(1f, 0f, 0f),
            new Vector3(2f, 0f, 0f),
        };

        Assert.Throws<ArgumentOutOfRangeException>(() => SplineMath.EvaluatePath(pts, -1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => SplineMath.EvaluatePath(pts, 2f));
    }

    [Fact]
    public void EvaluatePath_CollinearPoints_StayCollinear()
    {
        // Evenly spaced collinear points along the X axis. Any sample must stay
        // on the line y = 0, z = 0.
        var pts = new[]
        {
            new Vector3(0f, 0f, 0f),
            new Vector3(1f, 0f, 0f),
            new Vector3(2f, 0f, 0f),
            new Vector3(3f, 0f, 0f),
        };

        for (int i = 0; i <= 20; i++)
        {
            float u = i / 20f;
            var r = SplineMath.EvaluatePath(pts, u);
            Assert.Equal(0f, r.Y, 4);
            Assert.Equal(0f, r.Z, 4);
            Assert.InRange(r.X, -0.0001f, 3.0001f);
        }
    }

    [Fact]
    public void EvaluatePath_TwoPoints_IsLinearMidpoint()
    {
        var pts = new[] { new Vector3(0f, 0f, 0f), new Vector3(4f, 0f, 0f) };
        // With duplicated end tangents a 2-point Catmull-Rom reduces to a
        // straight line, so the midpoint is the geometric midpoint.
        var mid = SplineMath.EvaluatePath(pts, 0.5f);
        AssertVecClose(new Vector3(2f, 0f, 0f), mid);
    }

    private static void AssertVecClose(Vector3 expected, Vector3 actual)
    {
        Assert.Equal(expected.X, actual.X, 4);
        Assert.Equal(expected.Y, actual.Y, 4);
        Assert.Equal(expected.Z, actual.Z, 4);
    }
}
