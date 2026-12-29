using System.Numerics;
using Acacia.Editor.Testing;
using Acacia.Engine.Lighting3D;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

// The script harness runs with no other test beside it.
[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class Light3DExceptionTests
{
    [Fact]
    public void LightsRefuseAValueWithItsErrorAndKeepTheirOwn()
    {
        WithComponent<DirectionalLight3D>(light =>
        {
            Refuses(Light3DError.IntensityOutOfRange, () => light.Intensity = float.NaN);
            Refuses(Light3DError.AngularDiameterOutOfRange, () => light.AngularDiameter = 181f);
            Refuses(Light3DError.ShadowResolutionOutOfRange, () => light.ShadowResolution = 0);
            Assert.Equal(1024u, light.ShadowResolution);
        });
        WithComponent<PointLight3D>(light =>
        {
            float range = light.Range;
            Refuses(Light3DError.RangeOutOfRange, () => light.Range = 0f);
            Refuses(Light3DError.SourceRadiusOutOfRange, () => light.SourceRadius = -1f);
            Assert.Equal(range, light.Range);
        });
        WithComponent<SpotLight3D>(light =>
        {
            light.InnerAngle = 0.25f;
            light.OuterAngle = 0.5f;
            Refuses(Light3DError.SpotAngleOutOfRange, () => light.InnerAngle = float.PositiveInfinity);
            Refuses(Light3DError.SpotAngleOutOfRange, () => light.OuterAngle = -0.01f);
            Refuses(Light3DError.InnerAngleExceedsOuter, () => light.InnerAngle = 0.6f);
            Refuses(Light3DError.InnerAngleExceedsOuter, () => light.OuterAngle = 0.2f);
            Assert.Equal((0.25f, 0.5f), (light.InnerAngle, light.OuterAngle));
        });
        WithComponent<RectLight>(light =>
        {
            light.Size = new Vector2(2, 3);
            Refuses(Light3DError.SizeOutOfRange, () => light.Size = Vector2.Zero);
            Refuses(Light3DError.SizeOutOfRange, () => light.Size = new Vector2(1, float.NaN));
            Assert.Equal(new Vector2(2, 3), light.Size);
        });
        WithComponent<DiscLight>(light =>
        {
            light.Radius = 2;
            Refuses(Light3DError.RadiusOutOfRange, () => light.Radius = 0);
            Refuses(Light3DError.RadiusOutOfRange, () => light.Radius = float.PositiveInfinity);
            Assert.Equal(2f, light.Radius);
        });
    }

    [Fact]
    public void ProbesRefuseAValueWithItsErrorAndKeepTheirOwn()
    {
        WithComponent<ReflectionProbe>(probe =>
        {
            probe.Size = new Vector3(4, 5, 6);
            Refuses(Light3DError.CenterOutOfRange, () => probe.Center = new Vector3(float.NaN, 0, 0));
            Refuses(Light3DError.SizeOutOfRange, () => probe.Size = Vector3.Zero);
            Refuses(Light3DError.RadiusOutOfRange, () => probe.Radius = float.NaN);
            Refuses(Light3DError.BlendDistanceOutOfRange, () => probe.BlendDistance = -1);
            Assert.Equal(new Vector3(4, 5, 6), probe.Size);
        });
        WithComponent<ProbeVolume>(volume =>
        {
            volume.BlendDistance = 2;
            volume.Priority = 7;
            Refuses(Light3DError.BlendDistanceOutOfRange, () => volume.BlendDistance = -1);
            Assert.Equal((2f, 7), (volume.BlendDistance, volume.Priority));
            Assert.Equal((11u, 11u, 11u), volume.ProbeCounts);
        });
    }

    [Fact]
    public void AColorKeepsItsChannelsAndDropsItsAlpha()
    {
        WithComponent<PointLight3D>(light =>
        {
            light.Color = new Color(1f, 0.5f, 0f, 0.25f);
            Assert.Equal(new Color(1f, 0.5f, 0f), light.Color);
        });
    }

    [Fact]
    public void ReflectionProbeCullingMaskRoundTripsAsRenderLayerMask()
    {
        WithComponent<ReflectionProbe>(probe =>
        {
            Assert.Equal(RenderLayerMask.All, probe.CullingMask);
            var mask = new RenderLayerMask(0b1010_0101u);
            probe.CullingMask = mask;
            Assert.Equal(mask, probe.CullingMask);
        });
    }

    [Fact]
    public void LightsRoundTripLayerMaskAsRenderLayerMask()
    {
        var mask = new RenderLayerMask(0b1010_0101u);
        WithComponent<DirectionalLight3D>(light =>
        {
            Assert.Equal(RenderLayerMask.All, light.LayerMask);
            light.LayerMask = mask;
            Assert.Equal(mask, light.LayerMask);
        });
        WithComponent<PointLight3D>(light =>
        {
            Assert.Equal(RenderLayerMask.All, light.LayerMask);
            light.LayerMask = mask;
            Assert.Equal(mask, light.LayerMask);
        });
        WithComponent<SpotLight3D>(light =>
        {
            Assert.Equal(RenderLayerMask.All, light.LayerMask);
            light.LayerMask = mask;
            Assert.Equal(mask, light.LayerMask);
        });
        WithComponent<RectLight>(light =>
        {
            Assert.Equal(RenderLayerMask.All, light.LayerMask);
            light.LayerMask = mask;
            Assert.Equal(mask, light.LayerMask);
        });
        WithComponent<DiscLight>(light =>
        {
            Assert.Equal(RenderLayerMask.All, light.LayerMask);
            light.LayerMask = mask;
            Assert.Equal(mask, light.LayerMask);
        });
    }

    [Fact]
    public void ReflectionProbeRequestCaptureMatchesRustErrors()
    {
        WithComponent<ReflectionProbe>(probe =>
        {
            Refuses(Light3DError.NotRealtimeProbe, () => probe.RequestCapture());
            probe.Mode = ReflectionProbeMode.Realtime;
            probe.RequestCapture();
            var missing = new ReflectionProbe(World.CreateNode(NodeDimension.D3).Entity);
            Refuses(Light3DError.MissingReflectionProbe, () => missing.RequestCapture());
        });
    }

    private static void Refuses(Light3DError error, Action write) =>
        Assert.Equal(error, Assert.Throws<Light3DException>(write).Error);

    private static void WithComponent<T>(Action<T> test)
        where T : Component
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "3D light errors",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component",
                "acacia_light3d_last_error"
            )
        )
            return;
        using var harness = new ScriptHarness();
        test(harness.AddComponent<T>(World.CreateNode(NodeDimension.D3)));
    }
}
