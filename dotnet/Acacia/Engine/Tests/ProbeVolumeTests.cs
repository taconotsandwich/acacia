using System.Numerics;
using Acacia.Engine.Lighting3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class ProbeVolumeTests
{
    [Fact]
    public void ProbeDataRoundTripsCountsAndUsesSceneNodePath()
    {
        var channels = Enumerable.Range(0, 240).Select(i => (ushort)i).ToArray();
        var expected = (ushort[])channels.Clone();
        var data = new ProbeVolumeDataAsset(2, 3, 2, channels);
        Assert.Equal((2u, 3u, 2u), data.Counts);
        Assert.Equal(expected, data.Rgba16Float);
        var node = Guid.Parse("d30d537a-dc23-42ba-a417-063c6158d05a");
        Assert.Equal(
            Path.Combine("scenes", $"room.lighting-probes-{node:D}.acaciadata"),
            ProbeVolumeDataAsset.BakedPath(Path.Combine("scenes", "room.acacia"), node)
        );
        channels[0] ^= 255;
        ushort[] returned = data.Rgba16Float;
        returned[0] ^= 255;
        Assert.Equal(expected, data.Rgba16Float);
    }

    [Fact]
    public void ProbeDataRejectsInvalidCountsAndLengths()
    {
        Assert.Throws<ArgumentException>(() => new ProbeVolumeDataAsset(1, 2, 2, new ushort[64]));
        Assert.Throws<ArgumentException>(() => new ProbeVolumeDataAsset(2, 65, 2, new ushort[4160]));
        Assert.Throws<ArgumentException>(() => new ProbeVolumeDataAsset(2, 2, 2, new ushort[127]));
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
        var profile = new LightingBakeProfileAsset();
        Assert.Equal(256u, profile.samples);
        Assert.Equal(3u, profile.bounces);
        Assert.Equal(0ul, profile.seed);
        Assert.Equal(16u, profile.lightmap_texels_per_unit);
        Assert.Equal(1024u, profile.lightmap_max_size);
        Assert.True(profile.denoise_lightmaps);
    }
}
