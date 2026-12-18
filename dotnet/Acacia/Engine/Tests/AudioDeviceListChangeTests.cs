using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioDeviceListChangeTests
{
    [Fact]
    public void DuplexRemovalRenameAndDefaultReplacementHaveDistinctResults()
    {
        var input = new AudioDeviceInfo("duplex", AudioBackend.CoreAudio, "USB", AudioDeviceKind.Input, true, 1, 48000);
        var output = input with { Kind = AudioDeviceKind.Output, Channels = 2 };
        var renamed = input with { Name = "USB microphone (ü)", SampleRate = 44100 };
        var speakers = new AudioDeviceInfo(
            "speakers",
            AudioBackend.CoreAudio,
            "Speakers",
            AudioDeviceKind.Output,
            true,
            2,
            48000
        );
        var change = new AudioDeviceListChange(1, 4, new[] { input, output }, new[] { renamed, speakers });
        Assert.Equal(new[] { speakers }, change.Added);
        Assert.Equal(new[] { output }, change.Removed);
        Assert.Equal(new[] { new AudioDeviceUpdate(input, renamed) }, change.Updated);
        Assert.Null(change.DefaultChange(AudioDeviceKind.Input));
        Assert.Equal(new AudioDefaultDeviceChange("duplex", "speakers"), change.DefaultChange(AudioDeviceKind.Output));
        var lost = new AudioDeviceListChange(4, 5, change.Current, Array.Empty<AudioDeviceInfo>());
        Assert.Equal(new AudioDefaultDeviceChange("duplex", null), lost.DefaultChange(AudioDeviceKind.Input));
        Assert.Equal(2, change.Current.Count);
        Assert.Throws<ArgumentOutOfRangeException>(() => change.DefaultChange((AudioDeviceKind)7));
    }
}
