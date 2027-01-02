using System.Numerics;
using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("ZoneNative")]
public sealed class ZoneGeometryTests
{
    private static bool NativeGeometryAvailable() =>
        NativeFfiFixture.IsAvailable(
            "zones.geometry",
            "acacia_test_world_install",
            "acacia_test_world_uninstall",
            "acacia_zone_geometry2d_prepare",
            "acacia_zone_geometry2d_project",
            "acacia_zone_geometry2d_bounds",
            "acacia_zone_geometry2d_release",
            "acacia_zone_geometry3d_prepare",
            "acacia_zone_geometry3d_project",
            "acacia_zone_geometry3d_bounds",
            "acacia_zone_geometry3d_release"
        );

    [Fact]
    public void ZoneGeometry2D_PreparesProjectsAndDisposesAgainstNativeParry()
    {
        if (!NativeGeometryAvailable())
            return;

        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            using var global = ZoneGeometry2D.Prepare(
                new ZoneShape2D.Global(),
                new Vector2(float.NaN, float.PositiveInfinity),
                float.NaN,
                Vector2.Zero
            );
            Assert.Null(global.Bounds);
            var globalProj = global.Project(new Vector2(4f, -5f));
            Assert.True(globalProj.Inside);
            Assert.Equal(new Vector2(4f, -5f), globalProj.Point);
            Assert.Equal(0f, globalProj.Distance);

            var polyShape = new ZoneShape2D.Polygon([
                new(0f, 0f),
                new(0f, 2f),
                new(1f, 2f),
                new(1f, 1f),
                new(2f, 1f),
                new(2f, 0f),
            ]);
            using var poly = ZoneGeometry2D.Prepare(polyShape, new Vector2(10f, 0f), 0f, new Vector2(-1f, 1f));
            var bounds = Assert.IsType<ZoneBounds2D>(poly.Bounds);
            Assert.Equal(new Vector2(8f, 0f), bounds.Min);
            Assert.Equal(new Vector2(10f, 2f), bounds.Max);

            Assert.True(poly.Project(new Vector2(9.5f, 0.5f)).Inside);
            var notch = poly.Project(new Vector2(8.5f, 1.5f));
            Assert.False(notch.Inside);
            Assert.InRange(MathF.Abs(notch.Distance - 0.5f), 0f, 1e-4f);

            using var capsule = ZoneGeometry2D.Prepare(
                new ZoneShape2D.Capsule(1f, 0f),
                Vector2.Zero,
                0f,
                new Vector2(2f, 5f)
            );
            var capOut = capsule.Project(new Vector2(0f, 5f));
            Assert.False(capOut.Inside);
            Assert.InRange(MathF.Abs(capOut.Distance - 3f), 0f, 1e-4f);

            Assert.Equal(
                ZoneErrorCode.InvalidTransform,
                Assert
                    .Throws<ZoneException>(() =>
                        ZoneGeometry2D.Prepare(new ZoneShape2D.Rect(Vector2.One), Vector2.Zero, 0f, new Vector2(1f, 0f))
                    )
                    .Error
            );
            Assert.Equal(
                ZoneErrorCode.InvalidValue,
                Assert.Throws<ZoneException>(() => poly.Project(new Vector2(float.NaN, 0f))).Error
            );

            poly.Dispose();
            poly.Dispose(); // Idempotent dispose.
            Assert.Equal(
                ZoneErrorCode.StaleHandle,
                Assert.Throws<ZoneException>(() => poly.Project(Vector2.Zero)).Error
            );
            Assert.Equal(ZoneErrorCode.StaleHandle, Assert.Throws<ZoneException>(() => _ = poly.Bounds).Error);
        });
    }

    [Fact]
    public void ZoneGeometry3D_PreparesProjectsAndDisposesAgainstNativeParry()
    {
        if (!NativeGeometryAvailable())
            return;

        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            using var global = ZoneGeometry3D.Prepare(
                new ZoneShape3D.Global(),
                new Vector3(float.NaN),
                default,
                Vector3.Zero
            );
            Assert.Null(global.Bounds);
            Assert.True(global.Project(new Vector3(1f, 2f, 3f)).Inside);

            using var cyl = ZoneGeometry3D.Prepare(
                new ZoneShape3D.Cylinder(1f, 2f),
                Vector3.Zero,
                Quaternion.Identity,
                new Vector3(2f, 1.5f, -3f)
            );
            var cylTop = cyl.Project(new Vector3(1f, 5f, 0f));
            Assert.False(cylTop.Inside);
            Assert.InRange(Vector3.Distance(cylTop.Point, new Vector3(1f, 3f, 0f)), 0f, 1e-4f);
            Assert.InRange(MathF.Abs(cylTop.Distance - 2f), 0f, 1e-4f);

            var hullShape = new ZoneShape3D.ConvexHull([
                Vector3.Zero,
                new(2f, 0f, 0f),
                new(0f, 2f, 0f),
                new(0f, 0f, 2f),
                new(0.25f, 0.25f, 0.25f),
            ]);
            using var hull = ZoneGeometry3D.Prepare(
                hullShape,
                Vector3.Zero,
                new Quaternion(0f, 2f, 0f, 2f),
                Vector3.One
            );
            Assert.NotNull(hull.Bounds);
            Assert.False(hull.Project(new Vector3(10f, 0f, 0f)).Inside);

            Assert.Equal(
                ZoneErrorCode.InvalidTransform,
                Assert
                    .Throws<ZoneException>(() =>
                        ZoneGeometry3D.Prepare(
                            new ZoneShape3D.Sphere(1f),
                            Vector3.Zero,
                            new Quaternion(0f, 0f, 0f, 0f),
                            Vector3.One
                        )
                    )
                    .Error
            );

            hull.Dispose();
            Assert.Equal(
                ZoneErrorCode.StaleHandle,
                Assert.Throws<ZoneException>(() => hull.Project(Vector3.Zero)).Error
            );
        });
    }
}
