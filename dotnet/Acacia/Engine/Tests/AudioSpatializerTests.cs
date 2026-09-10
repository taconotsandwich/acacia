using System;
using System.Text;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioSpatializerTests
{
    [Theory]
    [InlineData("panning")]
    [InlineData("hrtf")]
    [InlineData("custom-耳")]
    public void NamedSpatializerSetsTheUtf8LengthAndPresenceFlag(string name)
    {
        var options = FfiAudioPlayOptions.From(new AudioPlayOptions { Spatializer = new AudioSpatializer(name) });
        Assert.Equal((uint)FfiAudioPlayOptionFlags.Spatializer, options.Flags);
        Assert.Equal((uint)Encoding.UTF8.GetByteCount(name), options.SpatializerLength);
    }

    [Fact]
    public void InvalidNamesAreRejectedBeforeNativeCalls()
    {
        foreach (string name in new[] { "", " ", new string('耳', 86) })
            Assert.Throws<ArgumentException>(() => FfiAudioPlayOptions.From(new AudioPlayOptions { Spatializer = new AudioSpatializer(name) }));
        Assert.Throws<ArgumentException>(() => FfiAudioPlayOptions.From(new AudioPlayOptions { Spatializer = default(AudioSpatializer) }));
    }
}
