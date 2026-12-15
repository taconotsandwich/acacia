using System.Numerics;
using Acacia.Engine.Lighting3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class ReflectionProbeTests
{
    [Fact]
    public void CubeDataRoundTripsMipChainAndUsesSceneNodePath()
    {
        var channels = Enumerable.Repeat((ushort)0x3c00, 120).ToArray();
        var expected = (ushort[])channels.Clone();
        var data = new ReflectionProbeDataAsset(2, 2, channels);
        Assert.Equal(2u, data.FaceSize);
        Assert.Equal(2u, data.MipCount);
        Assert.Equal(expected, data.Rgba16Float);
        var node = Guid.Parse("d30d537a-dc23-42ba-a417-063c6158d05a");
        Assert.Equal(
            Path.Combine("scenes", $"room.lighting-reflection-{node:D}.acaciadata"),
            ReflectionProbeDataAsset.BakedPath(Path.Combine("scenes", "room.acacia"), node)
        );
        channels[0] ^= 255;
        ushort[] returned = data.Rgba16Float;
        returned[0] ^= 255;
        Assert.Equal(expected, data.Rgba16Float);
    }

    [Fact]
    public void CubeDataRejectsInvalidDimensionsAndLengths()
    {
        Assert.Throws<ArgumentException>(() => new ReflectionProbeDataAsset(0, 1, new ushort[24]));
        Assert.Throws<ArgumentException>(() => new ReflectionProbeDataAsset(3, 1, new ushort[24]));
        Assert.Throws<ArgumentException>(() => new ReflectionProbeDataAsset(2, 3, new ushort[120]));
        Assert.Throws<ArgumentException>(() => new ReflectionProbeDataAsset(2, 2, new ushort[24]));
        Assert.Throws<ArgumentException>(() => new ReflectionProbeDataAsset(1u << 31, 1, Array.Empty<ushort>()));
    }

    [Fact]
    public void ProbeRejectsInvalidAuthoredValuesBeforeNativeCalls()
    {
        var probe = new ReflectionProbe(new EntityRef(new Entity { Bits = 1 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => probe.Mode = (ReflectionProbeMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => probe.Update = (ReflectionProbeUpdate)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => probe.Influence = (ReflectionProbeInfluence)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => probe.Size = Vector3.Zero);
        Assert.Throws<ArgumentOutOfRangeException>(() => probe.Radius = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => probe.BlendDistance = -1);
    }
}
