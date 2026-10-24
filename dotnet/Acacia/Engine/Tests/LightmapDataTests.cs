using Acacia.Engine.Lighting3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class LightmapDataTests
{
    [Fact]
    public void DirectionalDataRoundTripsLayersCoverageAndNodePath()
    {
        var channels = Enumerable.Range(0, 2 * 3 * 16).Select(i => (ushort)i).ToArray();
        var data = new LightmapData(2, 3, channels);
        byte[] bytes = data.Encode();
        Assert.Equal(new byte[] { 65, 76, 77, 80, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0 }, bytes[..16]);
        var decoded = LightmapData.Decode(bytes);
        Assert.Equal((2u, 3u), decoded.Size);
        Assert.Equal(channels, decoded.Rgba16Float);
        Assert.Equal(Path.Combine("room.lighting.acaciadata", "lightmaps", $"{Guid.Empty:D}.lightmap"), LightmapData.BakedPath("room.acacia", Guid.Empty));
        bytes[16] ^= 255;
        Assert.Equal(channels, decoded.Rgba16Float);
    }

    [Fact]
    public void DirectionalDataRejectsInvalidDimensionsHeadersAndPayloads()
    {
        Assert.Throws<ArgumentException>(() => new LightmapData(0, 1, Array.Empty<ushort>()));
        Assert.Throws<ArgumentException>(() => new LightmapData(1, 2049, Array.Empty<ushort>()));
        Assert.Throws<ArgumentException>(() => new LightmapData(1, 1, new ushort[15]));
        var bytes = new LightmapData(1, 1, new ushort[16]).Encode();
        Assert.Throws<ArgumentException>(() => LightmapData.Decode(bytes[..^1]));
        Assert.Throws<ArgumentException>(() => LightmapData.Decode(bytes.Concat(new byte[] { 0 }).ToArray()));
        bytes[4] = 2;
        Assert.Throws<ArgumentException>(() => LightmapData.Decode(bytes));
    }
}
