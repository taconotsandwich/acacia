using System.Reflection;
using Acacia.Engine.Lighting3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class ReflectionProbeTests
{
    [Fact]
    public void BakedReflectionProbeAssetLeavesPublicGameApi()
    {
        Assert.False(typeof(ReflectionProbeDataAsset).IsPublic);
        Assert.Empty(typeof(ReflectionProbeDataAsset).GetConstructors(BindingFlags.Public | BindingFlags.Instance));
    }

    [Fact]
    public void ProbeRejectsUndefinedEnumValuesBeforeNativeCalls()
    {
        var probe = new ReflectionProbe(new Entity(1));
        Assert.Throws<ArgumentOutOfRangeException>(() => probe.Mode = (ReflectionProbeMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => probe.Update = (ReflectionProbeUpdate)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => probe.Influence = (ReflectionProbeInfluence)255);
    }
}
