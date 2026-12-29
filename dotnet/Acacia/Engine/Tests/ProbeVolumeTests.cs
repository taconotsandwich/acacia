using System.Reflection;
using Acacia.Engine.Lighting3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class ProbeVolumeTests
{
    [Fact]
    public void BakedProbeVolumeAssetLeavesPublicGameApi()
    {
        Assert.False(typeof(ProbeVolumeDataAsset).IsPublic);
        Assert.Empty(typeof(ProbeVolumeDataAsset).GetConstructors(BindingFlags.Public | BindingFlags.Instance));
    }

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
}
