using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioSpatializerTests
{
    [Theory]
    [InlineData("panning")]
    [InlineData("hrtf")]
    [InlineData("custom-耳")]
    public void NamedSpatializerSetsThePresenceFlag(string name)
    {
        var options = FfiAudioPlayOptions.From(new AudioPlayOptions { Spatializer = new AudioSpatializer(name) });
        Assert.Equal((uint)FfiAudioPlayOptionFlags.Spatializer, options.Flags);
    }

    [Fact]
    public void InvalidNamesAreRejectedBeforeNativeCalls()
    {
        foreach (string name in new[] { "", " ", new string('耳', 86) })
            Assert.Throws<ArgumentException>(() =>
                FfiAudioPlayOptions.From(new AudioPlayOptions { Spatializer = new AudioSpatializer(name) })
            );
        Assert.Throws<ArgumentException>(() =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { Spatializer = default(AudioSpatializer) })
        );
        foreach (string name in new[] { "", " " })
            Assert.Throws<ArgumentException>(() => Audio.Audio.SetDefaultSpatializer(new AudioSpatializer(name)));
        Assert.Throws<ArgumentException>(() => Audio.Audio.SetDefaultSpatializer(default(AudioSpatializer)));
    }
}
