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
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                FfiAudioPlayOptions.From(new AudioPlayOptions { Spatializer = new AudioSpatializer(name) })
            );
        foreach (string name in new[] { "", " " })
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                Audio.Audio.SetDefaultSpatializer(new AudioSpatializer(name))
            );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            Audio.Audio.SetAudioObjects(
                new()
                {
                    Bus = "Music",
                    MaxObjects = 4,
                    Fallback = new AudioSpatializer(" "),
                }
            )
        );
    }

    [Fact]
    public void AnUnsetSpatializerIsPanning()
    {
        Assert.Equal("panning", default(AudioSpatializer).Name);
        Assert.Equal(AudioSpatializer.Panning, new AudioSpatializer("panning"));
        Assert.Equal(AudioSpatializer.Hrtf, new AudioSpatializer("hrtf"));
        Assert.NotEqual(AudioSpatializer.Panning, AudioSpatializer.Hrtf);
    }
}
