using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A <see cref="Zone3D"/> checks every authored value in managed code before
/// it crosses to the native zone, so the validation cases run without a
/// native world.
/// </summary>
public class Zone3DTests
{
    private static Entity TestEntity(ulong bits) => new Entity(bits);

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
    public void BlendDistance_RejectsNegativeAndNonFiniteValuesBeforeNativeCall(float length)
    {
        var zone = new Zone3D(TestEntity(681));

        Assert.Throws<ArgumentOutOfRangeException>(() => zone.BlendDistance = length);
    }

    [Fact]
    public void Shape_ValidationRejectsInvalidPayloadsBeforeNativeCall()
    {
        var zone = new Zone3D(TestEntity(682));

        Assert.Throws<ArgumentNullException>(() => zone.Shape = null!);

        ZoneShape3D[] invalidShapes =
        [
            new ZoneShape3D.Box(new Vector3(1f, 0f, 1f)),
            new ZoneShape3D.Sphere(-1f),
            new ZoneShape3D.Capsule(0f, 1f),
            new ZoneShape3D.Capsule(1f, -0.1f),
            new ZoneShape3D.Cylinder(1f, 0f),
            new ZoneShape3D.ConvexHull([Vector3.Zero, Vector3.UnitX, Vector3.UnitY]),
            new ZoneShape3D.ConvexHull([Vector3.Zero, Vector3.UnitX, new Vector3(1f, 1f, 0f), Vector3.UnitY]),
        ];
        foreach (ZoneShape3D bad in invalidShapes)
        {
            var err = Assert.Throws<ZoneException>(() => bad.Validate());
            Assert.Equal(ZoneErrorCode.InvalidShape, err.Error);
            var setErr = Assert.Throws<ZoneException>(() => zone.Shape = bad);
            Assert.Equal(ZoneErrorCode.InvalidShape, setErr.Error);
        }
    }

    [Fact]
    public void ConvexHull_CopiesAndClonesPointsIndependently()
    {
        Vector3[] source = [Vector3.Zero, Vector3.UnitX, Vector3.UnitY, Vector3.UnitZ];
        var hull = new ZoneShape3D.ConvexHull(source);
        source[0] = new Vector3(99f, 99f, 99f);
        Assert.Equal(Vector3.Zero, hull.Points[0]);

        var cloned = Assert.IsType<ZoneShape3D.ConvexHull>(hull.Clone());
        Assert.Equal(hull, cloned);
        hull.Validate();
    }

    [Fact]
    public void ZoneLayerMask_BuildsMasksLikeTheOtherLayerDomains()
    {
        Assert.Equal(0u, ZoneLayerMask.None.Value);
        Assert.Equal(uint.MaxValue, ZoneLayerMask.All.Value);
        Assert.Equal(1u, ZoneLayerMask.Default.Value);
        Assert.Equal(new ZoneLayerMask(8), ZoneLayerMask.GetMask(3));
        Assert.Equal(new ZoneLayerMask(0x80000000u), ZoneLayerMask.GetMask(31));
        Assert.Throws<ArgumentOutOfRangeException>(() => ZoneLayerMask.GetMask(32));
        Assert.Equal(ZoneLayerMask.None, ZoneLayerMask.NamesToMask());
        Assert.Throws<ArgumentNullException>(() => ZoneLayerMask.NamesToMask(null!));
        Assert.Throws<ArgumentException>(() => ZoneLayerMask.NamesToMask(" "));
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
        if (
            !NativeFfiFixture.IsAvailable(
                "zones.zone3d",
                "acacia_zone3d_get",
                "acacia_zone3d_get_points",
                "acacia_zone3d_set",
                "acacia_zone3d_get_falloff",
                "acacia_zone3d_set_falloff",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return; // Fresh checkout without a built runtime: nothing to probe.

        var zone = new Zone3D(TestEntity(683));

        Assert.Throws<InvalidOperationException>(() => zone.Weight);
        Assert.Throws<InvalidOperationException>(() => zone.Weight = 0.5f);
        Assert.Throws<InvalidOperationException>(() => zone.Falloff);
        Assert.Throws<InvalidOperationException>(() => zone.Falloff = null);
    }

    [Fact]
    public void Falloff_ReadsBackFromTheKeysItCarriesToTheNativeZone()
    {
        Curve<float>[] falloffs =
        [
            Curve<float>.FromPairs([(0f, 1f), (0.5f, 0.25f), (1f, 0f)]),
            new Curve<float>(
                [
                    CurveKey<float>.Hermite(0f, 1f, 0f, -0.5f) with
                    {
                        OutWeight = 0.25f,
                    },
                    CurveKey<float>.Hermite(1f, 0f, -2f, 0f),
                ],
                CurveInterpolation.CubicHermite
            )
            {
                PostExtrapolation = CurveExtrapolation.Linear,
            },
            new Curve<float>([new CurveKey<float>(0f, 1f, Ease.InQuad), new CurveKey<float>(1f, 0f)]),
        ];
        foreach (Curve<float> falloff in falloffs)
        {
            Curve<float> read = Curve<float>.ReadScalarNative(
                falloff.NativeKeys,
                falloff.Interpolation,
                falloff.PreExtrapolation,
                falloff.PostExtrapolation,
                normalized: true
            );

            Assert.Equal(falloff.Keys, read.Keys);
            Assert.Equal(falloff.Interpolation, read.Interpolation);
            Assert.Equal(falloff.PreExtrapolation, read.PreExtrapolation);
            Assert.Equal(falloff.PostExtrapolation, read.PostExtrapolation);
        }
    }

    [Fact]
    public unsafe void Falloff_TakesItsKeyCountFromTheCallThatCopiesTheKeys()
    {
        Curve<float> falloff = Curve<float>.FromPairs([(0f, 1f), (1f, 0f)]);

        Curve<float>? read = ZoneInterop.ReadFalloff(
            TestEntity(685),
            (_, outKeys, capacity, outCount, outInterpolation, _, _) =>
            {
                *(byte*)outInterpolation = (byte)falloff.Interpolation;
                if (capacity == 0)
                {
                    *(uint*)outCount = 3;
                    return StatusCode.InvalidArgument;
                }
                falloff.NativeKeys.CopyTo(new Span<FfiCurveKey>((void*)outKeys, checked((int)capacity)));
                *(uint*)outCount = 2;
                return StatusCode.Ok;
            },
            "The falloff did not read"
        );

        Assert.NotNull(read);
        Assert.Equal(falloff.Keys, read.Keys);
    }

    [Fact]
    public void Falloff_WithoutKeysReadsAsNull()
    {
        Assert.Null(
            ZoneInterop.ReadFalloff(TestEntity(686), (_, _, _, _, _, _, _) => StatusCode.Ok, "The falloff did not read")
        );
    }

    [Fact]
    public void Falloff_RejectsCurvesNotNormalizedOverTheUnitIntervalBeforeNativeCall()
    {
        var zone = new Zone3D(TestEntity(684));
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
            Assert.Equal(nameof(Zone3D), err.TypeName);
            Assert.Equal("falloff", err.Field);
        }
    }
}
