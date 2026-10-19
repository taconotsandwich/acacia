using System.Numerics;

using Acacia.Engine.Environments;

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

    private static EntityRef TestEntity(ulong bits) =>
        new(new Entity { Bits = bits });
}
