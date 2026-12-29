using System.Reflection;
using Acacia.Engine.Lighting3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class LightmapDataTests
{
    [Fact]
    public void BakedLightmapAssetLeavesPublicGameApi()
    {
        Assert.False(typeof(LightmapDataAsset).IsPublic);
        Assert.Empty(typeof(LightmapDataAsset).GetConstructors(BindingFlags.Public | BindingFlags.Instance));
    }
}
