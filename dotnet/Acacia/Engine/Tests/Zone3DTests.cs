using System.Numerics;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A <see cref="Zone3D"/> checks every authored value in managed code before
/// it crosses to the native zone, so the validation cases run without a
/// native world.
/// </summary>
public class Zone3DTests
{
    private static EntityRef TestEntity(ulong bits) => new(new Entity { Bits = bits });

    [Theory]
    [InlineData(float.NaN)]
    [InlineData(-0.1f)]
    [InlineData(1.1f)]
    public void Weight_RejectsValuesOutsideTheUnitIntervalBeforeNativeCall(float weight)
    {
        var zone = new Zone3D(TestEntity(680));

        Assert.Throws<ArgumentOutOfRangeException>(() => zone.Weight = weight);
    }

    [Theory]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    [InlineData(-1f)]
    public void Lengths_RejectNegativeAndNonFiniteValuesBeforeNativeCall(float length)
    {
        var zone = new Zone3D(TestEntity(681));

        Assert.Throws<ArgumentOutOfRangeException>(() => zone.BlendDistance = length);
        Assert.Throws<ArgumentOutOfRangeException>(() => zone.SphereRadius = length);
        Assert.Throws<ArgumentOutOfRangeException>(() => zone.BoxSize = new Vector3(1f, length, 1f));
    }

    [Fact]
    public void Shape_RejectsUndefinedShapesBeforeNativeCall()
    {
        var zone = new Zone3D(TestEntity(682));

        Assert.Throws<ArgumentOutOfRangeException>(() => zone.Shape = (ZoneShape3D)3);
    }

    [Fact]
    public void ZoneLayerMask_BuildsMasksLikeTheOtherLayerDomains()
    {
        Assert.Equal(0u, ZoneLayerMask.None.Value);
        Assert.Equal(uint.MaxValue, ZoneLayerMask.All.Value);
        Assert.Equal(1u, ZoneLayerMask.Default.Value);
        Assert.Equal(8u, ZoneLayerMask.GetMask(3));
        Assert.Equal(0x80000000u, ZoneLayerMask.GetMask(31));
        Assert.Throws<ArgumentOutOfRangeException>(() => ZoneLayerMask.GetMask(32));
        Assert.Throws<ArgumentException>(() => ZoneLayerMask.NameToLayer(" "));
        Assert.Throws<ArgumentOutOfRangeException>(() => ZoneLayerMask.LayerToName(-1));
    }

    [Fact]
    public void Zone3D_ReachesTheNativeZone()
    {
        // The FFI symbols must resolve, proving they are retained. With no
        // world installed in the test host, the native side reports an error,
        // which surfaces as an InvalidOperationException: the call is wired,
        // never a silent success.
        if (!NativeFfiFixture.IsAvailable(
                "zones.zone3d",
                "acacia_zone3d_get",
                "acacia_zone3d_set",
                "acacia_get_last_error",
                "acacia_clear_error"))
            return; // Fresh checkout without a built runtime: nothing to probe.

        var zone = new Zone3D(TestEntity(683));

        Assert.Throws<InvalidOperationException>(() => zone.Weight);
        Assert.Throws<InvalidOperationException>(() => zone.Weight = 0.5f);
    }
}
