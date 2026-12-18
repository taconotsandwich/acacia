using Acacia.Engine.Audio;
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
        Assert.Single(entries, entry => entry.IsDefault);
        if (System.Environment.GetEnvironmentVariable("ACACIA_REQUIRE_JACK_BACKEND") == "1")
            Assert.True(entries.Single(entry => entry.Backend == AudioBackend.Jack).Compiled);
        foreach (AudioBackendInfo entry in entries)
        {
            Assert.True(Enum.IsDefined(entry.Backend));
            Assert.True(!entry.Available || entry.Compiled);
            Assert.True(!entry.IsDefault || entry.Compiled);
            Assert.True(!entry.Input || entry.Compiled);
            Assert.True(!entry.Output || entry.Compiled);
            Assert.Equal(entry.Compiled && entry.Backend == AudioBackend.Jack, entry.ServerControlsRateAndBuffer);
            Assert.Equal(
                entry.Compiled && entry.Backend is AudioBackend.Asio or AudioBackend.Jack,
                entry.SharedDuplexRateAndBuffer
            );
            Assert.Equal(
                entry.Compiled && entry.Backend is AudioBackend.Jack or AudioBackend.PipeWire,
                entry.ExternalPortRouting
            );
        }
    }

    [Fact]
    public void BackendSelectionRejectsUnknownValuesBeforeNativeAccess()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.Audio.SwitchOutputDevice(null, (AudioBackend)255));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Audio.Audio.SwitchOutputDevice("alsa:default", (AudioBackend)254)
        );
    }
}
