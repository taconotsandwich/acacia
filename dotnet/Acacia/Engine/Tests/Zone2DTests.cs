using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A <see cref="Zone2D"/> checks every authored value in managed code before
/// it crosses to the native zone, so the validation cases run without a
/// native world.
/// </summary>
public class Zone2DTests
{
    private static Entity TestEntity(ulong bits) => new Entity(bits);

    [Theory]
    [InlineData(float.NaN)]
    [InlineData(-0.1f)]
    [InlineData(1.1f)]
    public void Weight_RejectsValuesOutsideTheUnitIntervalBeforeNativeCall(float weight)
    {
        var zone = new Zone2D(TestEntity(690));

        Assert.Throws<ArgumentOutOfRangeException>(() => zone.Weight = weight);
    }

    [Theory]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    [InlineData(-1f)]
    public void BlendDistance_RejectsNegativeAndNonFiniteValuesBeforeNativeCall(float length)
    {
        var zone = new Zone2D(TestEntity(691));

        Assert.Throws<ArgumentOutOfRangeException>(() => zone.BlendDistance = length);
    }

    [Fact]
    public void Shape_ValidationRejectsInvalidPayloadsBeforeNativeCall()
    {
        var zone = new Zone2D(TestEntity(692));

        Assert.Throws<ArgumentNullException>(() => zone.Shape = null!);

        ZoneShape2D[] invalidShapes =
        [
            new ZoneShape2D.Rect(new Vector2(1f, 0f)),
            new ZoneShape2D.Rect(new Vector2(-1f, 2f)),
            new ZoneShape2D.Circle(0f),
            new ZoneShape2D.Circle(float.NaN),
            new ZoneShape2D.Capsule(0f, 1f),
            new ZoneShape2D.Capsule(1f, -0.1f),
            new ZoneShape2D.Polygon([Vector2.Zero, Vector2.UnitX]),
            new ZoneShape2D.Polygon([Vector2.Zero, new Vector2(1f, 0f), new Vector2(2f, 0f)]),
            new ZoneShape2D.Polygon([
                new Vector2(0f, 0f),
                new Vector2(2f, 2f),
                new Vector2(2f, 0f),
                new Vector2(0f, 2f),
            ]),
        ];
        foreach (ZoneShape2D bad in invalidShapes)
        {
            var err = Assert.Throws<ZoneException>(() => bad.Validate());
            Assert.Equal(ZoneErrorCode.InvalidShape, err.Error);
            var setErr = Assert.Throws<ZoneException>(() => zone.Shape = bad);
            Assert.Equal(ZoneErrorCode.InvalidShape, setErr.Error);
        }
    }

    [Fact]
    public void Polygon_CopiesAndClonesPointsIndependently()
    {
        Vector2[] source = [new(0f, 0f), new(2f, 0f), new(1f, 2f)];
        var poly = new ZoneShape2D.Polygon(source);
        source[0] = new Vector2(99f, 99f);
        Assert.Equal(Vector2.Zero, poly.Points[0]);

        var cloned = Assert.IsType<ZoneShape2D.Polygon>(poly.Clone());
        Assert.Equal(poly, cloned);
        Assert.Equal(poly.Points.Count, cloned.Points.Count);
        poly.Validate();
    }

    [Fact]
    public void Zone2D_ReachesTheNativeZone()
    {
        // The FFI symbols must resolve, proving they are retained. With no
        // world installed in the test host, the native side reports an error,
        // which surfaces as an InvalidOperationException: the call is wired,
        // never a silent success.
        if (
            !NativeFfiFixture.IsAvailable(
                "zones.zone2d",
                "acacia_zone2d_get",
                "acacia_zone2d_get_points",
                "acacia_zone2d_set",
                "acacia_zone2d_get_falloff",
                "acacia_zone2d_set_falloff",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return; // Fresh checkout without a built runtime: nothing to probe.

        var zone = new Zone2D(TestEntity(693));

        Assert.Throws<InvalidOperationException>(() => zone.Weight);
        Assert.Throws<InvalidOperationException>(() => zone.Weight = 0.5f);
        Assert.Throws<InvalidOperationException>(() => zone.Falloff);
        Assert.Throws<InvalidOperationException>(() => zone.Falloff = null);
    }

    [Fact]
    public void Falloff_RejectsCurvesNotNormalizedOverTheUnitIntervalBeforeNativeCall()
    {
        var zone = new Zone2D(TestEntity(694));
        Curve<float>[] invalid =
        [
            Curve<float>.FromPairs([(0f, 1f), (2f, 0f)]),
            Curve<float>.FromPairs([(0.25f, 1f), (1f, 0f)]),
            Curve<float>.Constant(1f),
        ];
        foreach (Curve<float> falloff in invalid)
        {
            var err = Assert.Throws<ZoneException>(() => zone.Falloff = falloff);
            Assert.Equal(ZoneErrorCode.InvalidValue, err.Error);
            Assert.Equal(nameof(Zone2D), err.TypeName);
            Assert.Equal("falloff", err.Field);
        }
    }
}
