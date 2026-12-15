using Acacia.Engine.Lighting3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class LightmapDataTests
{
    [Fact]
    public void DirectionalDataRoundTripsLayersCoverageAndNodePath()
    {
        var channels = Enumerable.Range(0, 96).Select(i => (ushort)i).ToArray();
        var expected = (ushort[])channels.Clone();
        var data = new LightmapDataAsset(2, 3, channels);
        Assert.Equal((2u, 3u), data.Size);
        Assert.Equal(expected, data.Rgba16Float);
        var node = Guid.Parse("d30d537a-dc23-42ba-a417-063c6158d05a");
        Assert.Equal(
            Path.Combine("scenes", $"room.lighting-lightmap-{node:D}.acaciadata"),
            LightmapDataAsset.BakedPath(Path.Combine("scenes", "room.acacia"), node)
        );
        channels[0] ^= 255;
        ushort[] returned = data.Rgba16Float;
        returned[0] ^= 255;
        Assert.Equal(expected, data.Rgba16Float);
    }

    [Fact]
    public void DirectionalDataRejectsInvalidDimensionsAndLengths()
    {
        Assert.Throws<ArgumentException>(() => new LightmapDataAsset(0, 1, Array.Empty<ushort>()));
        Assert.Throws<ArgumentException>(() => new LightmapDataAsset(1, 2049, Array.Empty<ushort>()));
        Assert.Throws<ArgumentException>(() => new LightmapDataAsset(1, 1, new ushort[15]));
    }
}
