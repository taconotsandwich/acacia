using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class SkyFeatureTests
{
    [Fact]
    public void SkyQualityHasMatchingNativeDefaultsAndValidatedProperties()
    {
        var feature = new AcaciaSkyFeatureAsset();
        Assert.Equal(32, feature.AerialSlices);
        Assert.Equal(SkyEnvironmentUpdate.OnChange, feature.EnvironmentUpdate);
        Assert.Equal(CloudQuality.Reference, feature.CloudsQuality);
        Assert.Throws<ArgumentOutOfRangeException>(() => feature.AerialSlices = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => feature.AerialSlices = 129);
        Assert.Throws<ArgumentOutOfRangeException>(() => feature.EnvironmentUpdate = (SkyEnvironmentUpdate)2);
        Assert.Throws<ArgumentOutOfRangeException>(() => feature.CloudsQuality = (CloudQuality)4);
        feature.AerialSlices = 64;
        feature.EnvironmentUpdate = SkyEnvironmentUpdate.EveryFrame;
        feature.CloudsQuality = CloudQuality.High;
        var settings = feature.GetSettings().ToDictionary(setting => setting.Key, setting => setting.Value);
        Assert.Equal(64, settings["aerial_slices"]);
        Assert.Equal(1, settings["environment_update"]);
        Assert.Equal(3, settings["clouds_quality"]);
    }
}
