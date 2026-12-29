using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class LightingBakeProfileAssetTests
{
    [Fact]
    public void BakeProfileDefaultsMatchTheBaker()
    {
        var profile = new LightingBakeProfileAsset();
        Assert.Equal(256u, profile.Samples);
        Assert.Equal(3u, profile.Bounces);
        Assert.Equal(0ul, profile.Seed);
        Assert.Equal(16u, profile.LightmapTexelsPerUnit);
        Assert.Equal(1024u, profile.LightmapMaxSize);
        Assert.True(profile.DenoiseLightmaps);
    }

    [Fact]
    public void BakeProfileRejectsUnknownKeysAndLeavesEngineAssembly()
    {
        var profile = new LightingBakeProfileAsset();
        var error = Assert.Throws<TreeValueException>(() =>
            TreeSerializer.ReadDataAsset(ref profile, new Dictionary<string, object> { ["rays"] = 4L })
        );
        Assert.Equal(("rays", "unknown key."), (error.Path, error.Detail));
        Assert.Null(typeof(Asset).Assembly.GetType("Acacia.Engine.Lighting3D.LightingBakeProfileAsset"));
    }
}
