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
        var data = new ReflectionProbeData(2, 2, channels);
        byte[] bytes = data.Encode();
        Assert.Equal(new byte[] { 65, 67, 85, 66, 1, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0 }, bytes[..16]);
        var decoded = ReflectionProbeData.Decode(bytes);
        Assert.Equal(2u, decoded.FaceSize);
        Assert.Equal(2u, decoded.MipCount);
        Assert.Equal(channels, decoded.Rgba16Float);
        var node = Guid.Parse("d30d537a-dc23-42ba-a417-063c6158d05a");
        Assert.Equal(Path.Combine("scenes", "room.lighting.acaciadata", "reflections", $"{node:D}.cube"), ReflectionProbeData.BakedPath(Path.Combine("scenes", "room.acacia"), node));
    }

    [Fact]
    public void CubeDataRejectsInvalidDimensionsHeadersAndLengths()
    {
        Assert.Throws<ArgumentException>(() => new ReflectionProbeData(0, 1, new ushort[24]));
        Assert.Throws<ArgumentException>(() => new ReflectionProbeData(3, 1, new ushort[24]));
        Assert.Throws<ArgumentException>(() => new ReflectionProbeData(2, 3, new ushort[120]));
        Assert.Throws<ArgumentException>(() => new ReflectionProbeData(2, 2, new ushort[24]));
        Assert.Throws<ArgumentException>(() => new ReflectionProbeData(1u << 31, 1, Array.Empty<ushort>()));
        var bytes = new ReflectionProbeData(1, 1, new ushort[24]).Encode();
        Assert.Throws<ArgumentException>(() => ReflectionProbeData.Decode(bytes[..^1]));
        Assert.Throws<ArgumentException>(() => ReflectionProbeData.Decode(bytes.Concat(new byte[] { 0 }).ToArray()));
        bytes[4] = 2;
        Assert.Throws<ArgumentException>(() => ReflectionProbeData.Decode(bytes));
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
