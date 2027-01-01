using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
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
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.SwitchOutputDevice(""));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.SwitchOutputDevice("   "));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.OpenSecondaryOutput("", "Master"));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.OpenSecondaryOutput("phones", ""));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            Audio.Audio.OpenSecondaryOutput("phones", "Master", "")
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            Audio.Audio.OpenSecondaryOutput("phones", "Master", "   ")
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.SetSecondaryOutputVolume("", 0f));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => Audio.Audio.SetAudioObjects("", 4));
        AudioExceptionTests.Refused(AudioError.InvalidBus, () => Audio.Audio.SetAudioObjects(" ", 4));
        AudioExceptionTests.Refused(AudioError.InvalidBus, () => Audio.Audio.StartHapticBus("", 0));
    }

    [Fact]
    public void WithoutAWorld_EveryCallThrows()
    {
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.OutputMode);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.OutputModePending);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.OutputFallbackBackend);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.OutputFallbackBackend = null);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.SetOutputMode(AudioOutputMode.Manual));
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.Render(new float[34].AsSpan()));
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.Render(17));
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.OutputFormat);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.OutputDeviceSelectionSupported);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.MixFormat);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.MixLayout);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.SessionState);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.SessionError);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.ResumeSession());
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.OutputError);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.SwitchOutputDevice(null));
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.SwitchOutputDevice("core:speakers"));
    }

    [Fact]
    public void ManualRenderingRejectsInvalidModeAndNegativeFrameCount()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.Audio.SetOutputMode((AudioOutputMode)255));
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.Audio.OutputFallbackBackend = (AudioBackend)254);
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.Audio.Render(-1));
    }
}
