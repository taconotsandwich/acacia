using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioCaptureTests
{
    private static int Offset<T>(string field) => Marshal.OffsetOf<T>(field).ToInt32();

    [Fact]
    public void FfiAudioCaptureStatus_MatchesNativeLayout()
    {
        Assert.Equal(24, Marshal.SizeOf<FfiAudioCaptureStatus>());
        Assert.Equal(0, Offset<FfiAudioCaptureStatus>(nameof(FfiAudioCaptureStatus.Frames)));
        Assert.Equal(8, Offset<FfiAudioCaptureStatus>(nameof(FfiAudioCaptureStatus.DroppedFrames)));
        Assert.Equal(16, Offset<FfiAudioCaptureStatus>(nameof(FfiAudioCaptureStatus.Finished)));
        Assert.Equal(17, Offset<FfiAudioCaptureStatus>(nameof(FfiAudioCaptureStatus.HasError)));
        Assert.Equal(18, Offset<FfiAudioCaptureStatus>(nameof(FfiAudioCaptureStatus.Paused)));
    }

    [Fact]
    public void Options_DefaultLikeTheRustOptions()
    {
        var options = new AudioCaptureOptions();
        Assert.Equal(AudioCaptureFormat.Int16, options.Format);
        Assert.Equal(1000u, options.BufferMs);
    }

    [Fact]
    public void StartCapture_BadArguments_ThrowBeforeNativeCall()
    {
        Assert.Throws<ArgumentNullException>(() =>
            AudioMixer.StartCapture(AudioBusId.Master, null!, new AudioCaptureOptions())
        );
        Assert.Throws<ArgumentException>(() =>
            AudioMixer.StartCapture(AudioBusId.Master, "", new AudioCaptureOptions())
        );
        Assert.Throws<ArgumentException>(() =>
            AudioMixer.StartCapture(AudioBusId.Master, "   ", new AudioCaptureOptions())
        );
        Assert.Equal(
            "invalid audio parameter buffer_ms: must be longer than zero",
            AudioExceptionTests
                .Refused(AudioError.InvalidParameter, () =>
                    AudioMixer.StartCapture(AudioBusId.Master, "take.wav", new AudioCaptureOptions { BufferMs = 0 })
                )
                .Message
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioMixer.StartCapture(
                AudioBusId.Master,
                "take.wav",
                new AudioCaptureOptions { Format = (AudioCaptureFormat)2 }
            )
        );
    }

    [Fact]
    public void WithoutAWorld_EveryCallThrows()
    {
        Assert.Throws<InvalidOperationException>(() =>
            AudioMixer.StartCapture(AudioBusId.Master, "take.wav", new AudioCaptureOptions())
        );
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StopCapture(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.SetCapturePaused(AudioBusId.Master, true));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.IsCaptureRunning(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.CaptureStatus(AudioBusId.Master));
    }
}
