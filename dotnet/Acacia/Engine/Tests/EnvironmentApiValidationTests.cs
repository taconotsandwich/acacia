using System.Numerics;
using Acacia.Engine.Environments;
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public class EnvironmentApiValidationTests
{
    [Fact]
    public void Atmosphere_RejectsInvalidValuesBeforeNativeCall()
    {
        var atmosphere = new Atmosphere(TestEntity(1));

        Assert.Throws<ArgumentOutOfRangeException>(() => atmosphere.SeaLevel = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => atmosphere.PlanetRadius = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => atmosphere.Thickness = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => atmosphere.Rayleigh = new Vector3(0.005f, -0.01f, 0.03f));
        Assert.Throws<ArgumentOutOfRangeException>(() => atmosphere.Mie = new Vector3(float.NaN, 0f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => atmosphere.Ozone = new Vector3(0f, 0f, -1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => atmosphere.Haze = -0.5f);
        Assert.Throws<ArgumentOutOfRangeException>(() => atmosphere.GroundAlbedo = new Vector3(0.3f, 1.01f, 0.3f));
    }

    [Fact]
    public void Atmosphere_IsAnEnableableComponent()
    {
        Assert.True(typeof(IEnableableComponent).IsAssignableFrom(typeof(Atmosphere)));
        Assert.True(typeof(Component3D).IsAssignableFrom(typeof(Atmosphere)));
    }

    [Fact]
    public void SkyCubemap_RejectsInvalidLuminanceBeforeNativeCall()
    {
        var sky = new SkyCubemap(TestEntity(1));

        Assert.Throws<ArgumentOutOfRangeException>(() => sky.Luminance = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => sky.Luminance = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => sky.Luminance = float.PositiveInfinity);
    }

    [Fact]
    public void SkyCubemap_IsAnEnableableComponent()
    {
        Assert.True(typeof(IEnableableComponent).IsAssignableFrom(typeof(SkyCubemap)));
        Assert.True(typeof(Component3D).IsAssignableFrom(typeof(SkyCubemap)));
    }

    [Fact]
    public void SkyCubemap_FacesAreTextureReferences()
    {
        foreach (string face in new[] { "PositiveX", "NegativeX", "PositiveY", "NegativeY", "PositiveZ", "NegativeZ" })
            Assert.Equal(typeof(AssetRef<TextureAsset>), typeof(SkyCubemap).GetProperty(face)!.PropertyType);
    }

    [Fact]
    public void SkyRotationRejectsNonFiniteValuesBeforeNativeAccess()
    {
        var sky = new SkyCubemap(TestEntity(1));
        Assert.Throws<ArgumentOutOfRangeException>(() => sky.Rotation = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => sky.Rotation = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => sky.Rotation = float.NegativeInfinity);
    }

    private static Entity TestEntity(ulong bits) => new Entity(bits);

    [Fact]
    public void UnsetOverridesInheritTheComponentDefaults()
    {
        AtmosphereOverride atmosphere = default;
        Assert.Equal(SettingOverride<bool>.Inherit(true), atmosphere.Enabled);
        Assert.Equal(SettingOverride<float>.Inherit(6360f), atmosphere.PlanetRadius);
        Assert.Equal(SettingOverride<float>.Inherit(1f), atmosphere.Haze);
        atmosphere.Haze = SettingOverride<float>.Set(2f);
        Assert.Equal(SettingOverride<float>.Set(2f), atmosphere.Haze);

        VolumetricCloudsOverride clouds = default;
        Assert.Equal(SettingOverride<float>.Inherit(0.5f), clouds.Coverage);
    }
}
