using System.Numerics;
using Acacia.Engine.Environments;
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public class VolumetricCloudsTests
{
    [Fact]
    public unsafe void CloudsNativeBridgeRejectsInvalidDataBeforeWorldAccess()
    {
        Assert.True(
            NativeFfiFixture.IsAvailable(
                "environment.clouds",
                "acacia_environment_clouds_get",
                "acacia_environment_clouds_set"
            )
        );
        Assert.Equal(52, System.Runtime.InteropServices.Marshal.SizeOf<FfiVolumetricClouds>());
        var data = new FfiVolumetricClouds { Thickness = 2000f, Coverage = -1f };
        Assert.Equal(
            StatusCode.InvalidArgument,
            NativeMethods.acacia_environment_clouds_set(new Entity { Bits = 1 }, (nint)(&data))
        );
        Assert.Equal(
            StatusCode.InvalidArgument,
            NativeMethods.acacia_environment_clouds_get(new Entity { Bits = 1 }, 0)
        );
    }

    [Fact]
    public void CloudsRejectInvalidValuesBeforeNativeAccess()
    {
        var clouds = new VolumetricClouds(new EntityRef(new Entity { Bits = 1 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => clouds.BottomAltitude = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => clouds.Thickness = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => clouds.Coverage = 1.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => clouds.CloudType = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => clouds.Extinction = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => clouds.ScatteringAlbedo = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => clouds.Wind = new Vector2(0f, float.NaN));
    }

    [Fact]
    public void CloudsAreEnableableAndWeatherIsATextureReference()
    {
        Assert.True(typeof(IEnableableComponent).IsAssignableFrom(typeof(VolumetricClouds)));
        Assert.True(typeof(Component3D).IsAssignableFrom(typeof(VolumetricClouds)));
        Assert.Equal(typeof(AssetRef<TextureAsset>), typeof(VolumetricClouds).GetProperty("WeatherMap")!.PropertyType);
    }
}
