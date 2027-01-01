using System.Numerics;
using Acacia.Editor.Testing;
using Acacia.Engine.Lighting3D;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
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
            Assert.Equal(0.00925f, light.AngularDiameter);
            Refuses(Light3DError.IntensityOutOfRange, () => light.Intensity = float.NaN);
            Refuses(Light3DError.AngularDiameterOutOfRange, () => light.AngularDiameter = MathF.PI + 0.1f);
            Refuses(Light3DError.ShadowResolutionOutOfRange, () => light.ShadowResolution = 0);
            Refuses(Light3DError.ShadowResolutionOutOfRange, () => light.ShadowResolution = -1);
            Refuses(Light3DError.ColorTemperatureOutOfRange, () => light.ColorTemperature = 999f);
            Refuses(Light3DError.ColorTemperatureOutOfRange, () => light.ColorTemperature = 20001f);
            Refuses(Light3DError.VolumetricIntensityOutOfRange, () => light.VolumetricIntensity = -0.1f);
            Refuses(Light3DError.ShadowBiasOutOfRange, () =>
                light.ShadowBias = new ShadowBias
                {
                    Depth = -0.01f,
                    Slope = 1.5f,
                    Normal = 0.02f,
                }
            );
            Refuses(Light3DError.CookieSizeOutOfRange, () => light.CookieSize = Vector2.Zero);
            Refuses(Light3DError.CookieSizeOutOfRange, () => light.CookieSize = new Vector2(1f, float.NaN));
            Assert.Equal(1024, light.ShadowResolution);
            Assert.Equal(6500f, light.ColorTemperature);
            Assert.Equal(1f, light.VolumetricIntensity);
            Assert.Equal(new Vector2(10f, 10f), light.CookieSize);
            Assert.Null(light.ShadowBias);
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
            Refuses(Light3DError.SpotAngleOutOfRange, () => light.OuterAngle = MathF.PI / 2f + 0.01f);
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
            Assert.Equal(new Vector3Int(11, 11, 11), volume.ProbeCounts);
        });
    }

    [Fact]
    public void ARefusedValueSaysItsRuleInTheMessage()
    {
        WithComponent<DirectionalLight3D>(light =>
        {
            SaysRule("light intensity must be finite and non-negative", () => light.Intensity = float.NaN);
            SaysRule("light angular diameter must be finite and in 0..=PI radians", () =>
                light.AngularDiameter = MathF.PI + 0.1f
            );
            SaysRule("light shadow resolution must be greater than zero", () => light.ShadowResolution = 0);
            SaysRule("light color temperature must be finite and in 1000..=20000 K", () =>
                light.ColorTemperature = 999f
            );
        });
        WithComponent<PointLight3D>(light =>
        {
            SaysRule("light range must be finite and positive", () => light.Range = 0f);
            SaysRule("light source radius must be finite and non-negative", () => light.SourceRadius = -1f);
        });
        WithComponent<SpotLight3D>(light =>
        {
            light.InnerAngle = 0.25f;
            light.OuterAngle = 0.5f;
            SaysRule("spot light angles must be finite and in 0..=PI/2 radians", () => light.OuterAngle = -0.01f);
            SaysRule("spot light inner angle must not exceed its outer angle", () => light.InnerAngle = 0.6f);
        });
        WithComponent<RectLight>(light =>
            SaysRule("every side of a light's or probe's size must be finite and positive", () =>
                light.Size = Vector2.Zero
            )
        );
        WithComponent<ReflectionProbe>(probe =>
        {
            SaysRule("reflection probe center must be finite", () => probe.Center = new Vector3(float.NaN, 0, 0));
            SaysRule("only realtime reflection probes can request a capture", () => probe.RequestCapture());
        });
        WithComponent<ProbeVolume>(volume =>
            SaysRule("probe blend distance must be finite and non-negative", () => volume.BlendDistance = -1)
        );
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
    public void LightsRoundTripTemperatureVolumetricAndShadowBias()
    {
        var defaultBias = new ShadowBias();
        Assert.Equal(default, defaultBias);
        Assert.Equal((0.005f, 1.5f, 0.02f), (defaultBias.Depth, defaultBias.Slope, defaultBias.Normal));
        var customBias = new ShadowBias
        {
            Depth = 0.01f,
            Slope = 2.5f,
            Normal = 0.04f,
        };

        WithComponent<DirectionalLight3D>(light =>
        {
            Assert.False(light.UseColorTemperature);
            Assert.Equal(6500f, light.ColorTemperature);
            Assert.Equal(1f, light.VolumetricIntensity);
            Assert.Null(light.ShadowBias);
            light.UseColorTemperature = true;
            light.ColorTemperature = 3200f;
            light.VolumetricIntensity = 2.5f;
            light.ShadowBias = customBias;
            Assert.True(light.UseColorTemperature);
            Assert.Equal(3200f, light.ColorTemperature);
            Assert.Equal(2.5f, light.VolumetricIntensity);
            Assert.Equal(customBias, light.ShadowBias);
            light.ShadowBias = null;
            Assert.Null(light.ShadowBias);
        });
        WithComponent<PointLight3D>(light =>
        {
            light.UseColorTemperature = true;
            light.ColorTemperature = 2700f;
            light.VolumetricIntensity = 0f;
            light.ShadowBias = customBias;
            Assert.True(light.UseColorTemperature);
            Assert.Equal(2700f, light.ColorTemperature);
            Assert.Equal(0f, light.VolumetricIntensity);
            Assert.Equal(customBias, light.ShadowBias);
            Refuses(Light3DError.ColorTemperatureOutOfRange, () => light.ColorTemperature = float.NaN);
            Refuses(Light3DError.VolumetricIntensityOutOfRange, () =>
                light.VolumetricIntensity = float.PositiveInfinity
            );
            Refuses(Light3DError.ShadowBiasOutOfRange, () =>
                light.ShadowBias = new ShadowBias
                {
                    Depth = 0f,
                    Slope = -1f,
                    Normal = 0f,
                }
            );
        });
        WithComponent<SpotLight3D>(light =>
        {
            light.UseColorTemperature = true;
            light.ColorTemperature = 12000f;
            light.VolumetricIntensity = 0.5f;
            light.ShadowBias = customBias;
            Assert.True(light.UseColorTemperature);
            Assert.Equal(12000f, light.ColorTemperature);
            Assert.Equal(0.5f, light.VolumetricIntensity);
            Assert.Equal(customBias, light.ShadowBias);
            Refuses(Light3DError.ShadowBiasOutOfRange, () =>
                light.ShadowBias = new ShadowBias
                {
                    Depth = 0f,
                    Slope = 0f,
                    Normal = float.NaN,
                }
            );
        });
        WithComponent<RectLight>(light =>
        {
            light.UseColorTemperature = true;
            light.ColorTemperature = 4000f;
            light.ShadowBias = customBias;
            Assert.True(light.UseColorTemperature);
            Assert.Equal(4000f, light.ColorTemperature);
            Assert.Equal(customBias, light.ShadowBias);
            Refuses(Light3DError.ShadowBiasOutOfRange, () =>
                light.ShadowBias = new ShadowBias
                {
                    Depth = -0.01f,
                    Slope = 1.5f,
                    Normal = 0.02f,
                }
            );
        });
        WithComponent<DiscLight>(light =>
        {
            light.UseColorTemperature = true;
            light.ColorTemperature = 5500f;
            light.ShadowBias = customBias;
            Assert.True(light.UseColorTemperature);
            Assert.Equal(5500f, light.ColorTemperature);
            Assert.Equal(customBias, light.ShadowBias);
            Refuses(Light3DError.ColorTemperatureOutOfRange, () => light.ColorTemperature = 500f);
        });
    }

    [Fact]
    public void LightsRoundTripCookieAndIesProfile()
    {
        var cookieAsset = TextureRef.From(
            new AssetRef<TextureAsset>(new AssetId(Guid.Parse("11111111-2222-3333-4444-555555555555")))
        );
        var iesAsset = TextureRef.From(
            new AssetRef<TextureAsset>(new AssetId(Guid.Parse("66666666-7777-8888-9999-aaaaaaaaaaaa")))
        );

        WithComponent<DirectionalLight3D>(light =>
        {
            Assert.Equal(TextureRef.Empty, light.Cookie);
            Assert.Equal(new Vector2(10f, 10f), light.CookieSize);
            light.Cookie = cookieAsset;
            light.CookieSize = new Vector2(16f, 8f);
            Assert.Equal(cookieAsset, light.Cookie);
            Assert.Equal(new Vector2(16f, 8f), light.CookieSize);
            light.Cookie = TextureRef.Empty;
            Assert.Equal(TextureRef.Empty, light.Cookie);
        });
        WithComponent<PointLight3D>(light =>
        {
            Assert.Equal(TextureRef.Empty, light.Cookie);
            Assert.Equal(TextureRef.Empty, light.IesProfile);
            light.Cookie = cookieAsset;
            light.IesProfile = iesAsset;
            Assert.Equal(cookieAsset, light.Cookie);
            Assert.Equal(iesAsset, light.IesProfile);
            light.Cookie = TextureRef.Empty;
            light.IesProfile = TextureRef.Empty;
            Assert.Equal(TextureRef.Empty, light.Cookie);
            Assert.Equal(TextureRef.Empty, light.IesProfile);
        });
        WithComponent<SpotLight3D>(light =>
        {
            Assert.Equal(TextureRef.Empty, light.Cookie);
            Assert.Equal(TextureRef.Empty, light.IesProfile);
            light.Cookie = cookieAsset;
            light.IesProfile = iesAsset;
            Assert.Equal(cookieAsset, light.Cookie);
            Assert.Equal(iesAsset, light.IesProfile);
            light.Cookie = TextureRef.Empty;
            light.IesProfile = TextureRef.Empty;
            Assert.Equal(TextureRef.Empty, light.Cookie);
            Assert.Equal(TextureRef.Empty, light.IesProfile);
        });
        WithComponent<RectLight>(light =>
        {
            Assert.Equal(TextureRef.Empty, light.Cookie);
            light.Cookie = cookieAsset;
            Assert.Equal(cookieAsset, light.Cookie);
            light.Cookie = TextureRef.Empty;
            Assert.Equal(TextureRef.Empty, light.Cookie);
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

    [Fact]
    public void LightBakeModeValuesAndReadOnlyPropertiesMatchContract()
    {
        Assert.Equal(
            new[] { LightBakeMode.Mixed, LightBakeMode.Realtime, LightBakeMode.Baked },
            Enum.GetValues<LightBakeMode>()
        );
        Assert.Equal((byte)0, (byte)LightBakeMode.Mixed);
        Assert.Equal((byte)1, (byte)LightBakeMode.Realtime);
        Assert.Equal((byte)2, (byte)LightBakeMode.Baked);

        foreach (
            var lightType in new[]
            {
                typeof(DirectionalLight3D),
                typeof(PointLight3D),
                typeof(SpotLight3D),
                typeof(RectLight),
                typeof(DiscLight),
            }
        )
        {
            var prop = lightType.GetProperty(nameof(DirectionalLight3D.BakeMode));
            Assert.NotNull(prop);
            Assert.Equal(typeof(LightBakeMode), prop.PropertyType);
            Assert.True(prop.CanRead);
            Assert.False(prop.CanWrite);
            Assert.Null(prop.SetMethod);
        }

        WithComponent<DirectionalLight3D>(light =>
        {
            Assert.Equal(LightBakeMode.Mixed, light.BakeMode);
            light.Intensity = 4f;
            Assert.Equal(LightBakeMode.Mixed, light.BakeMode);
        });
        WithComponent<PointLight3D>(light =>
        {
            Assert.Equal(LightBakeMode.Mixed, light.BakeMode);
            light.Intensity = 120f;
            Assert.Equal(LightBakeMode.Mixed, light.BakeMode);
        });
        WithComponent<SpotLight3D>(light =>
        {
            Assert.Equal(LightBakeMode.Mixed, light.BakeMode);
            light.Intensity = 90f;
            Assert.Equal(LightBakeMode.Mixed, light.BakeMode);
        });
        WithComponent<RectLight>(light =>
        {
            Assert.Equal(LightBakeMode.Mixed, light.BakeMode);
            light.Intensity = 60f;
            Assert.Equal(LightBakeMode.Mixed, light.BakeMode);
        });
        WithComponent<DiscLight>(light =>
        {
            Assert.Equal(LightBakeMode.Mixed, light.BakeMode);
            light.Intensity = 50f;
            Assert.Equal(LightBakeMode.Mixed, light.BakeMode);
        });
    }

    private static void Refuses(Light3DError error, Action write) =>
        Assert.Equal(error, Assert.Throws<Light3DException>(write).Error);

    private static void SaysRule(string rule, Action write) =>
        Assert.Contains(rule, Assert.Throws<Light3DException>(write).Message, StringComparison.Ordinal);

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
