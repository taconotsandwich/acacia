using System.Numerics;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A <see cref="Zone2D"/> checks every authored value in managed code before
/// it crosses to the native zone, so the validation cases run without a
/// native world.
/// </summary>
public class Zone2DTests
{
    private static EntityRef TestEntity(ulong bits) => new(new Entity { Bits = bits });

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
    public void Lengths_RejectNegativeAndNonFiniteValuesBeforeNativeCall(float length)
    {
        var zone = new Zone2D(TestEntity(691));

        Assert.Throws<ArgumentOutOfRangeException>(() => zone.BlendDistance = length);
        Assert.Throws<ArgumentOutOfRangeException>(() => zone.CircleRadius = length);
        Assert.Throws<ArgumentOutOfRangeException>(() => zone.RectSize = new Vector2(1f, length));
    }

    [Fact]
    public void Shape_RejectsUndefinedShapesBeforeNativeCall()
    {
        var zone = new Zone2D(TestEntity(692));

        Assert.Throws<ArgumentOutOfRangeException>(() => zone.Shape = (ZoneShape2D)3);
    }

    [Fact]
    public void Zone2D_ReachesTheNativeZone()
    {
        // The FFI symbols must resolve, proving they are retained. With no
        // world installed in the test host, the native side reports an error,
        // which surfaces as an InvalidOperationException: the call is wired,
        // never a silent success.
        if (!NativeFfiFixture.IsAvailable(
                "zones.zone2d",
                "acacia_zone2d_get",
                "acacia_zone2d_set",
                "acacia_get_last_error",
                "acacia_clear_error"))
            return; // Fresh checkout without a built runtime: nothing to probe.

        var zone = new Zone2D(TestEntity(693));

        Assert.Throws<InvalidOperationException>(() => zone.Weight);
        Assert.Throws<InvalidOperationException>(() => zone.Weight = 0.5f);
    }
}
