using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Zones;
using Xunit;
using ZoneRuntime = Acacia.Engine.Zones.Zones;

namespace Acacia.Engine.Tests;

[Collection("ZoneNative")]
public sealed class ZoneQueryRuntimeTests
{
    [Fact]
    public void ExposureSettings_DefaultsAndHelpersMatchRust()
    {
        var settings = default(ExposureSettings);
        Assert.Null(settings.Mode);
        Assert.Equal(15.0f, settings.Ev100);
        Assert.Equal(0.0f, settings.Compensation);
        Assert.Equal(-4.0f, settings.MinEv100);
        Assert.Equal(18.0f, settings.MaxEv100);
        Assert.Equal(3.0f, settings.DarkToLightSpeed);
        Assert.Equal(1.0f, settings.LightToDarkSpeed);
        Assert.Equal(ExposureMetering.Average, settings.Metering);
        Assert.Equal(10.0f, settings.LowPercent);
        Assert.Equal(90.0f, settings.HighPercent);

        float sunny16 = ExposureSettings.Ev100FromApertureShutterIso(16.0f, 1.0f / 125.0f, 100.0f);
        Assert.InRange(sunny16, 14.9f, 15.1f);

        var swapped = settings with { MinEv100 = 8.0f, MaxEv100 = 2.0f, LowPercent = 95.0f, HighPercent = -5.0f };
        Assert.Equal((2.0f, 8.0f), swapped.Ev100Range());
        Assert.Equal((0.0f, 0.95f), swapped.MeteredFractions());
        Assert.Equal(5.0f, swapped.AutomaticTargetEv100(2.0f));
        Assert.Equal(2.0f, swapped.AutomaticTargetEv100(float.NaN));

        float adapted = settings.AdaptedEv100(2.0f, 10.0f, 1.0f);
        float expected = 2.0f + 8.0f * (1.0f - MathF.Exp(-3.0f / 30.0f));
        Assert.InRange(MathF.Abs(adapted - expected), 0.0f, 1e-5f);
        Assert.Equal(10.0f, settings.AdaptedEv100(null, 10.0f, 0.016f));
    }

    [Fact]
    public void Prepare_Snapshots_QueryBuffers_And_Disposals_WorkAcrossDimensions()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "zones.queries",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_zone_prepare",
                "acacia_zone_query_buffer_create",
                "acacia_zone_query_buffer_reserve",
                "acacia_zone_query_buffer_info",
                "acacia_zone_query_buffer_release",
                "acacia_zone_snapshot2d_acquire",
                "acacia_zone_snapshot2d_info",
                "acacia_zone_snapshot2d_release",
                "acacia_zone_snapshot2d_query",
                "acacia_zone_snapshot2d_query_into",
                "acacia_zone_query2d_info",
                "acacia_zone_query2d_contributions",
                "acacia_zone_query2d_hits",
                "acacia_zone_query2d_resolve",
                "acacia_zone_query2d_release",
                "acacia_zone_snapshot3d_acquire",
                "acacia_zone_snapshot3d_info",
                "acacia_zone_snapshot3d_release",
                "acacia_zone_snapshot3d_query",
                "acacia_zone_snapshot3d_query_into",
                "acacia_zone_query3d_info",
                "acacia_zone_query3d_contributions",
                "acacia_zone_query3d_hits",
                "acacia_zone_query3d_resolve",
                "acacia_zone_query3d_release"
            )
        )
            return;

        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            using var batch = ZoneOverrideRegistry.BeginRegistration("zone-query-csharp-tests");
            using var parity = batch.Register<ParityZoneOverride>();
            batch.Commit();
            using var dynamicParity = ZoneDeclarations.Bind("acacia.tests.ParityOverride");

            ZoneRuntime.Install();
            ZoneRuntime.Prepare();

            using var snap2d = ZoneRuntime.Snapshot2D();
            using var snap3d = ZoneRuntime.Snapshot3D();
            Assert.Equal(0, snap2d.ZoneCount);
            Assert.Equal(0, snap3d.ZoneCount);
            Assert.True(snap2d.Revision >= 1ul);
            Assert.True(snap3d.Revision >= 1ul);

            var bad2d = Assert.Throws<ZoneException>(() =>
            {
                _ = snap2d.Query(new Vector2(float.NaN, 0f), ZoneLayerMask.All);
            });
            Assert.Equal(ZoneErrorCode.InvalidValue, bad2d.Error);
            var bad3d = Assert.Throws<ZoneException>(() =>
            {
                _ = snap3d.Query(new Vector3(0f, float.PositiveInfinity, 0f), ZoneLayerMask.All);
            });
            Assert.Equal(ZoneErrorCode.InvalidValue, bad3d.Error);

            using var buffer = new ZoneQueryBuffer(2);
            Assert.True(buffer.Capacity >= 2);
            buffer.Reserve(8);
            Assert.True(buffer.Capacity >= 8);

            using (var q2d = snap2d.QueryInto(new Vector2(3f, -4f), new ZoneLayerMask(0b101), buffer))
            {
                Assert.Equal(snap2d.Revision, q2d.SnapshotRevision);
                Assert.Equal(new Vector2(3f, -4f), q2d.Point);
                Assert.Equal(new ZoneLayerMask(0b101), q2d.Layers);
                Assert.Empty(q2d.Contributions(parity));
                Assert.Empty(q2d.Contributions(dynamicParity, _ => true));
                Span<ZoneHit> noHits = stackalloc ZoneHit[2];
                Assert.Equal(0, q2d.Hits(noHits));
                var hitList = new List<ZoneHit> { default };
                Assert.Equal(0, q2d.Hits(hitList));
                Assert.Empty(hitList);

                var baseOverride = new ParityZoneOverride { Distance = SettingOverride<float>.Set(9.5f) };
                Assert.Equal(9.5f, q2d.Resolve(parity, baseOverride).Distance.Value);

                var reserveErr = Assert.Throws<ZoneException>(() => buffer.Reserve(16));
                Assert.Equal(ZoneErrorCode.InvalidValue, reserveErr.Error);
                var disposeErr = Assert.Throws<ZoneException>(() => buffer.Dispose());
                Assert.Equal(ZoneErrorCode.InvalidValue, disposeErr.Error);
                var reuseErr = Assert.Throws<ZoneException>(() =>
                {
                    _ = snap3d.QueryInto(Vector3.Zero, ZoneLayerMask.All, buffer);
                });
                Assert.Equal(ZoneErrorCode.InvalidValue, reuseErr.Error);
            }

            using (var q3d = snap3d.QueryInto(new Vector3(1f, 2f, 3f), ZoneLayerMask.Default, buffer))
            {
                ZoneQuery shared = q3d;
                Assert.Equal(snap3d.Revision, shared.SnapshotRevision);
                Assert.Equal(new Vector3(1f, 2f, 3f), q3d.Point);
                Assert.Equal(ZoneLayerMask.Default, shared.Layers);
                Assert.Empty(shared.Contributions(parity));
                Assert.Equal(0, shared.Hits(Span<ZoneHit>.Empty));
                var sharedHits = new List<ZoneHit> { default, default };
                Assert.Equal(0, shared.Hits(sharedHits));
                Assert.Empty(sharedHits);

                var block = new SettingBlock(dynamicParity.Schema);
                block.Set("distance", SettingOverride<SettingValue>.Set(new SettingValue.Float(6.25f)));
                var resolvedBlock = shared.Resolve(dynamicParity, block, _ => true);
                Assert.Equal(new SettingValue.Float(6.25f), resolvedBlock.Get("distance").Value);
            }

            Assert.Equal(
                4.25f,
                ZoneRuntime
                    .Evaluate2D(
                        Vector2.Zero,
                        ZoneLayerMask.All,
                        parity,
                        new ParityZoneOverride { Distance = SettingOverride<float>.Set(4.25f) }
                    )
                    .Distance.Value
            );
            Assert.Equal(
                7.75f,
                ZoneRuntime
                    .Evaluate3D(
                        Vector3.Zero,
                        ZoneLayerMask.All,
                        parity,
                        new ParityZoneOverride { Distance = SettingOverride<float>.Set(7.75f) }
                    )
                    .Distance.Value
            );

            var released = snap3d.Query(Vector3.Zero, ZoneLayerMask.All);
            released.Dispose();
            Assert.Equal(
                ZoneErrorCode.StaleHandle,
                Assert.Throws<ZoneException>(() => released.Hits(new List<ZoneHit>())).Error
            );
            Assert.Throws<ZoneException>(() => released.Point);
            Assert.Throws<ZoneException>(() => released.Layers);
            Assert.Throws<ZoneException>(() => released.SnapshotRevision);
            released.Dispose();

            snap2d.Dispose();
            Assert.Equal(
                ZoneErrorCode.StaleHandle,
                Assert
                    .Throws<ZoneException>(() =>
                    {
                        _ = snap2d.Revision;
                    })
                    .Error
            );
        });
    }

    [Fact]
    public void Cameras_ZoneAnchor_And_ExposureSettings_RoundTripThroughNative()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "zones.camera_anchors",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_test_tween_camera_create",
                "acacia_entity_create",
                "acacia_camera2d_get",
                "acacia_camera2d_set",
                "acacia_camera3d_get",
                "acacia_camera3d_set",
                "acacia_zone_prepare",
                "acacia_zone_snapshot3d_acquire",
                "acacia_zone_snapshot3d_query",
                "acacia_zone_query3d_release"
            )
        )
            return;

        ZoneOverrideRuntimeTests.WithTestWorld(() =>
        {
            var anchor2d = NativeMethods.acacia_entity_create();
            var anchor3d = NativeMethods.acacia_entity_create();
            var cam2d = new Camera2D(new Entity(NativeTestFixtures.acacia_test_tween_camera_create(2)));
            var cam3d = new Camera3D(new Entity(NativeTestFixtures.acacia_test_tween_camera_create(0)));

            Assert.Null(cam2d.ZoneAnchor);
            cam2d.ZoneAnchor = anchor2d;
            Assert.Equal(anchor2d, cam2d.ZoneAnchor);
            cam2d.ZoneAnchor = null;
            Assert.Null(cam2d.ZoneAnchor);
            Assert.Null(cam2d.PixelSnapMode);
            Assert.Null(cam2d.UpscaleFilter);
            Assert.False(cam2d.SmoothCamera);
            cam2d.PixelSnapMode = PixelSnapMode.None;
            cam2d.UpscaleFilter = PixelUpscaleFilter.SharpBilinear;
            cam2d.SmoothCamera = true;
            Assert.Equal(PixelSnapMode.None, cam2d.PixelSnapMode);
            Assert.Equal(PixelUpscaleFilter.SharpBilinear, cam2d.UpscaleFilter);
            Assert.True(cam2d.SmoothCamera);
            cam2d.PixelSnapMode = null;
            cam2d.UpscaleFilter = null;
            Assert.Null(cam2d.PixelSnapMode);
            Assert.Null(cam2d.UpscaleFilter);

            Assert.Null(cam3d.ZoneAnchor);
            cam3d.ZoneAnchor = anchor3d;
            Assert.Equal(anchor3d, cam3d.ZoneAnchor);
            cam3d.ZoneAnchor = null;
            Assert.Null(cam3d.ZoneAnchor);

            cam3d.Exposure = new ExposureSettings { Ev100 = 11.5f, Compensation = -0.5f };
            ZoneRuntime.Install();
            ZoneRuntime.Prepare();

            var unqueried = cam3d.ResolveExposure();
            Assert.Equal(11.5f, unqueried.Ev100);
            Assert.Equal(-0.5f, unqueried.Compensation);

            using (var unregisteredQuery = ZoneRuntime.Query3D(Vector3.Zero, ZoneLayerMask.All))
            {
                var fallback = cam3d.ResolveExposure(unregisteredQuery);
                Assert.Equal(11.5f, fallback.Ev100);
                Assert.Equal(-0.5f, fallback.Compensation);
            }

            using var batch = ZoneOverrideRegistry.BeginRegistration("acacia-render3d");
            using var exp = batch.Register<ExposureOverride>();
            batch.Commit();

            var staleQuery = ZoneRuntime.Query3D(Vector3.Zero, ZoneLayerMask.All);
            var queried = cam3d.ResolveExposure(staleQuery);
            Assert.Equal(11.5f, queried.Ev100);
            Assert.Equal(-0.5f, queried.Compensation);

            staleQuery.Dispose();
            var staleErr = Assert.Throws<ZoneException>(() => cam3d.ResolveExposure(staleQuery));
            Assert.Equal(ZoneErrorCode.StaleHandle, staleErr.Error);
        });
    }

    [Fact]
    public void CurrentRenderZones_ReadsAbsentStateAndRejectsMissingWorld()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "zones.render_zones",
                "acacia_render_zones_get",
                "acacia_test_world_install",
                "acacia_test_world_uninstall"
            )
        )
            return;

        Assert.Throws<InvalidOperationException>(() => _ = CurrentRenderZones.Current);

        ZoneOverrideRuntimeTests.WithTestWorld(() => Assert.Null(CurrentRenderZones.Current));
    }
}
