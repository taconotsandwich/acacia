using System.Numerics;
using Acacia.Engine.Lighting3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class ProbeVolumeTests
{
    [Fact]
    public void ProbeDataRoundTripsCountsAndUsesSceneNodePath()
    {
        var channels = Enumerable.Range(0, 2 * 3 * 2 * 20).Select(i => (ushort)i).ToArray();
        var data = new ProbeVolumeData(2, 3, 2, channels);
        byte[] bytes = data.Encode();
        Assert.Equal(new byte[] { 65, 80, 82, 86, 2, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0 }, bytes[..20]);
        var decoded = ProbeVolumeData.Decode(bytes);
        Assert.Equal((2u, 3u, 2u), decoded.Counts);
        Assert.Equal(channels, decoded.Rgba16Float);
        var node = Guid.Parse("d30d537a-dc23-42ba-a417-063c6158d05a");
        Assert.Equal(Path.Combine("scenes", "room.lighting.acaciadata", "probes", $"{node:D}.probes"), ProbeVolumeData.BakedPath(Path.Combine("scenes", "room.acacia"), node));
    }

    [Fact]
    public void ProbeDataRejectsInvalidCountsHeadersAndLengths()
    {
        Assert.Throws<ArgumentException>(() => new ProbeVolumeData(1, 2, 2, new ushort[64]));
        Assert.Throws<ArgumentException>(() => new ProbeVolumeData(2, 65, 2, new ushort[4160]));
        Assert.Throws<ArgumentException>(() => new ProbeVolumeData(2, 2, 2, new ushort[127]));
        var bytes = new ProbeVolumeData(2, 2, 2, new ushort[160]).Encode();
        Assert.Throws<ArgumentException>(() => ProbeVolumeData.Decode(bytes[..^1]));
        Assert.Throws<ArgumentException>(() => ProbeVolumeData.Decode(bytes.Concat(new byte[] { 0 }).ToArray()));
        bytes[4] = 1;
        Assert.Throws<ArgumentException>(() => ProbeVolumeData.Decode(bytes));
    }

    [Fact]
    public void ProbeCountsPlaceOneProbeOnEachFaceAndStayInRange()
    {
        Assert.Equal((11u, 3u, 2u), ProbeVolume.ProbeCountsFor(new Vector3(10, 2.4f, 0.1f), 1));
        Assert.Equal((64u, 2u, 2u), ProbeVolume.ProbeCountsFor(new Vector3(1000, 1, 1), 1));
    }

    [Fact]
    public void VolumeRejectsInvalidAuthoredValuesBeforeNativeCalls()
    {
        var volume = new ProbeVolume(new EntityRef(new Entity { Bits = 1 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => volume.Mode = (ProbeVolumeMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => volume.Size = new Vector3(1, 0, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => volume.Size = new Vector3(float.NaN, 1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => volume.Spacing = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => volume.BlendDistance = -1);
    }

    [Fact]
    public void BakeProfileDefaultsMatchTheBaker()
    {
        var profile = new LightingBakeProfile();
        Assert.Equal(256u, profile.samples);
        Assert.Equal(3u, profile.bounces);
        Assert.Equal(0ul, profile.seed);
        Assert.Equal(16u, profile.lightmap_texels_per_unit);
        Assert.Equal(1024u, profile.lightmap_max_size);
        Assert.True(profile.denoise_lightmaps);
    }
}
