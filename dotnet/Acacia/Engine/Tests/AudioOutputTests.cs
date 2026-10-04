using System.Runtime.InteropServices;

using Xunit;

namespace Acacia.Engine.Tests;

public class AudioOutputTests
{
    [Fact]
    public void FfiAudioOutputFormat_MatchesNativeLayout()
    {
        Assert.Equal(56, Marshal.SizeOf<FfiAudioOutputFormat>());
        Assert.Equal(8, Marshal.OffsetOf<FfiAudioOutputFormat>(nameof(FfiAudioOutputFormat.Buffering)).ToInt32());
        Assert.Equal(6, Marshal.OffsetOf<FfiAudioOutputFormat>(nameof(FfiAudioOutputFormat.Backend)).ToInt32());
        Assert.Equal(0, Marshal.OffsetOf<FfiAudioOutputFormat>(nameof(FfiAudioOutputFormat.SampleRate)).ToInt32());
        Assert.Equal(4, Marshal.OffsetOf<FfiAudioOutputFormat>(nameof(FfiAudioOutputFormat.Channels)).ToInt32());
    }

    [Fact]
    public void SwitchOutputDevice_BlankId_ThrowsBeforeNativeCall()
    {
        Assert.Throws<ArgumentException>(() => Audio.SwitchOutputDevice(""));
        Assert.Throws<ArgumentException>(() => Audio.SwitchOutputDevice("   "));
    }

    [Fact]
    public void WithoutAWorld_EveryCallThrows()
    {
        Assert.Throws<InvalidOperationException>(() => Audio.OutputMode);
        Assert.Throws<InvalidOperationException>(() => Audio.OutputModePending);
        Assert.Throws<InvalidOperationException>(() => Audio.OutputFallbackBackend);
        Assert.Throws<InvalidOperationException>(() => Audio.OutputFallbackBackend = null);
        Assert.Throws<InvalidOperationException>(() => Audio.SetOutputMode(AudioOutputMode.Manual));
        Assert.Throws<InvalidOperationException>(() => Audio.Render(new float[34].AsSpan()));
        Assert.Throws<InvalidOperationException>(() => Audio.Render(17));
        Assert.Throws<InvalidOperationException>(() => Audio.OutputFormat);
        Assert.Throws<InvalidOperationException>(() => Audio.OutputDeviceSelectionSupported);
        Assert.Throws<InvalidOperationException>(() => Audio.MixFormat);
        Assert.Throws<InvalidOperationException>(() => Audio.MixLayout);
        Assert.Throws<InvalidOperationException>(() => Audio.SessionState);
        Assert.Throws<InvalidOperationException>(() => Audio.SessionError);
        Assert.Throws<InvalidOperationException>(() => Audio.ResumeSession());
        Assert.Throws<InvalidOperationException>(() => Audio.OutputError);
        Assert.Throws<InvalidOperationException>(() => Audio.SwitchOutputDevice(null));
        Assert.Throws<InvalidOperationException>(() => Audio.SwitchOutputDevice("core:speakers"));
    }

    [Fact]
    public void ManualRenderingRejectsInvalidModeAndNegativeFrameCount()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.SetOutputMode((AudioOutputMode)255));
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.OutputFallbackBackend = (AudioBackend)254);
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.Render(-1));
    }
}
