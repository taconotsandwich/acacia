using System.Numerics;
using Acacia.Engine.Curves;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="Spline2D"/>, <see cref="Spline3D"/> and <see cref="SplineData{T}"/>, matching
/// <c>crates/acacia-curve/src/tests/spline.rs</c> and <c>spline3d.rs</c>.
/// </summary>
public class SplineTests
{
    private const float Tol = 1e-5f;

    /// <summary>An L of two straight sides, 3 then 4 long.</summary>
    private static Spline2D Corner(bool closed = false) =>
        new()
        {
            Points = [new(Vector2.Zero), new(new Vector2(3f, 0f)), new(new Vector2(3f, 4f))],
            Closed = closed,
        };

    private static void Near(Vector2 expected, Vector2 actual) =>
        Assert.True(Vector2.Distance(expected, actual) <= Tol, $"{actual} != {expected}");

    private static void Near(Vector3 expected, Vector3 actual) =>
        Assert.True(Vector3.Distance(expected, actual) <= Tol, $"{actual} != {expected}");

    [Fact]
    public void LinearPoints_TraceStraightSidesByFractionAndDistance()
    {
        var corner = Corner();
        Assert.Equal(2, corner.SegmentCount);
        Assert.Equal(3, corner.Points.Count);
        Assert.False(corner.Closed);
        Near(new Vector2(1.5f, 0f), corner.PositionAt(0.25f));
        Near(new Vector2(3f, 1f), corner.PositionAt(0.625f));
        Near(new Vector2(3f, 4f), corner.PositionAt(2f));
        Near(new Vector2(3f, 2f), corner.PositionAtDistance(5f));
        Near(Vector2.UnitX, corner.TangentAt(0.25f));
        Near(Vector2.UnitY, corner.TangentAtDistance(6f));
        Assert.Equal(0f, corner.RotationAt(0.25f), Tol);
        Assert.Equal(MathF.PI / 2f, corner.RotationAtDistance(6f), Tol);
        Assert.Equal(7f, corner.Length, Tol);
    }

    [Fact]
    public void AClosedSpline_WrapsAndAddsItsClosingSide()
    {
        var closed = Corner(closed: true);
        Assert.Equal(3, closed.SegmentCount);
        Assert.Equal(12f, closed.Length, Tol);
        Near(Vector2.Zero, closed.PositionAt(1f));
        Near(new Vector2(2f, 0f), closed.PositionAtDistance(14f));
    }

    [Fact]
    public void AnEmptySpline_HoldsTheOriginAndHasNothingToFindOrSplit()
    {
        var empty = new Spline2D();
        Assert.Empty(empty.Points);
        Assert.Equal(0, empty.SegmentCount);
        Assert.Equal(Vector2.Zero, empty.PositionAt(0.5f));
        Assert.Equal(0f, empty.Length);
        Assert.False(empty.TryClosestPoint(Vector2.One, out _));
        Assert.False(empty.TrySplit(0.5f, out var split));
        Assert.Null(split);
    }

    [Fact]
    public void ClosestPoint_LiesOnTheCurveAtItsFraction()
    {
        Assert.True(Corner().TryClosestPoint(new Vector2(1f, 1f), out var nearest));
        Near(new Vector2(1f, 0f), nearest.Position);
        Assert.Equal(1f, nearest.Distance, Tol);
        Assert.Equal(1f / 6f, nearest.Fraction, Tol);
    }

    [Fact]
    public void Split_InsertsAPointAfterTheSegmentStartAndKeepsTheShape()
    {
        var auto = new Spline2D
        {
            Points =
            [
                new(Vector2.Zero, Mode: SplineTangentMode.Auto),
                new(new Vector2(2f, 2f), new Vector2(-1f, 0f), new Vector2(1f, 0f), SplineTangentMode.Continuous),
                new(new Vector2(4f, 0f), Mode: SplineTangentMode.Auto),
            ],
            Closed = true,
        };
        Assert.True(auto.TrySplit(0.5f, out var split));
        Assert.Equal(4, split.Points.Count);
        Assert.True(split.Closed);
        Assert.Equal(SplineTangentMode.Continuous, split.Points[2].Mode);
        Near(auto.PositionAt(0.5f), split.Points[2].Position);
        Assert.Equal(auto.Length, split.Length, 1e-4f);

        Assert.True(Corner().TrySplit(0.25f, out var straight));
        Assert.Equal(new SplinePoint2D(new Vector2(1.5f, 0f)), straight.Points[1]);
    }

    [Fact]
    public void InvalidPointsAndArguments_Throw()
    {
        Assert.Throws<ArgumentException>(
            () => new Spline2D { Points = [new(new Vector2(float.NaN, 0f))] }
        );
        Assert.Throws<ArgumentException>(
            () => new Spline2D { Points = [new(Vector2.Zero, Mode: (SplineTangentMode)9)] }
        );
        Assert.Throws<ArgumentException>(
            () => new Spline3D { Points = [new(Vector3.Zero, Roll: float.PositiveInfinity)] }
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => Corner().PositionAt(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => Corner().TrySplit(float.PositiveInfinity, out _));
    }

    [Fact]
    public void A3DSpline_RollsItsUpAboutTheTangent()
    {
        var path = new Spline3D
        {
            Points = [new(Vector3.Zero), new(new Vector3(10f, 0f, 0f), Roll: MathF.PI / 2f)],
        };
        Assert.Equal(10f, path.Length, Tol);
        Near(new Vector3(4f, 0f, 0f), path.PositionAtDistance(4f));
        Near(Vector3.UnitX, path.TangentAt(0.5f));
        Near(Vector3.UnitX, Vector3.Transform(Vector3.UnitZ, path.RotationAt(0f)));
        Near(Vector3.UnitY, Vector3.Transform(Vector3.UnitY, path.RotationAt(0f)));
        Near(Vector3.UnitZ, Vector3.Transform(Vector3.UnitY, path.RotationAtDistance(10f)));
        Assert.True(path.TryClosestPoint(new Vector3(3f, 2f, 0f), out var nearest));
        Near(new Vector3(3f, 0f, 0f), nearest.Position);
        Assert.True(path.TrySplit(0.5f, out var split));
        Assert.Equal(MathF.PI / 4f, split.Points[1].Roll, Tol);
    }

    [Fact]
    public void SplineData_KeepsOneValuePerPoint()
    {
        var heights = new SplineData<float>([1f, 0.5f, 2f]);
        Assert.Equal(3, heights.Count);
        Assert.False(heights.IsEmpty);
        Assert.True(heights.TryGet(1, out var height));
        Assert.Equal(0.5f, height);
        Assert.False(heights.TryGet(3, out _));
        Assert.False(heights.TryGet(-1, out _));
        Assert.Equal([1f, 0.5f, 2f], heights.Values);
        Assert.True(new SplineData<bool>([]).IsEmpty);
    }
}
