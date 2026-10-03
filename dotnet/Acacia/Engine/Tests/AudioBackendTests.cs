using Xunit;

namespace Acacia.Engine.Tests;

public class AudioBackendTests
{
    [Fact]
    public void DeviceIdentitySeparatesTheBackendFromAnOpaquePlatformId()
    {
        Assert.Equal(AudioBackend.Alsa, AudioBackends.FromDeviceId("alsa:hw:0,1"));
        Assert.Equal(AudioBackend.WebAudio, AudioBackends.FromDeviceId("webaudio:opaque"));
        foreach (string invalid in new[] { "", "default", "alsa:", "unknown:device" })
            Assert.Null(AudioBackends.FromDeviceId(invalid));
        Assert.Throws<ArgumentOutOfRangeException>(() => ((AudioBackend)255).Id());
    }

    [Fact]
    public void InventoryWorksWithoutAnAudioWorldAndSeparatesBuildFromAvailability()
    {
        IReadOnlyList<AudioBackendInfo> entries = AudioBackends.List();
        Assert.Equal(Enum.GetValues<AudioBackend>().Length, entries.Count);
        Assert.Single(entries.Where(entry => entry.IsDefault));
        foreach (AudioBackendInfo entry in entries)
        {
            Assert.True(Enum.IsDefined(entry.Backend));
            Assert.True(!entry.Available || entry.Compiled);
            Assert.True(!entry.IsDefault || entry.Compiled);
            Assert.True(!entry.Input || entry.Compiled);
            Assert.True(!entry.Output || entry.Compiled);
        }
    }

    [Fact]
    public void BackendSelectionRejectsUnknownValuesBeforeNativeAccess()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.SwitchOutputDevice(null, (AudioBackend)255));
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.SwitchOutputDevice("alsa:default", (AudioBackend)254));
    }
}
