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
}
