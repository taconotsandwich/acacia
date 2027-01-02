using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioRecordingTests
{
    [Fact]
    public void StatusPreservesLargeCountersAndNativeLayout()
    {
        Assert.Equal(40, Marshal.SizeOf<FfiAudioRecordingStatus>());
        Assert.Equal(32, Marshal.OffsetOf<FfiAudioRecordingStatus>(nameof(FfiAudioRecordingStatus.Paused)).ToInt32());
        var native = new FfiAudioRecordingStatus
        {
            Frames = (1UL << 54) + 1,
            MaxFrames = (1UL << 54) + 2,
            DroppedFrames = (1UL << 54) + 3,
            Discontinuities = (1UL << 54) + 4,
            Paused = 1,
            Finished = 1,
            LimitReached = 1,
        };
        var status = AudioRecordingStatus.FromNative(native);
        Assert.Equal(native.Frames, status.Frames);
        Assert.Equal(native.MaxFrames, status.MaxFrames);
        Assert.Equal(native.DroppedFrames, status.DroppedFrames);
        Assert.Equal((long)native.Discontinuities, status.Discontinuities);
        Assert.True(status.Paused && status.Finished && status.LimitReached);
    }

    [Fact]
    public void InvalidBudgetsFailBeforeNativeCalls()
    {
        Assert.Equal(2_880_000, new AudioRecordingOptions().MaxFrames);
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioMixer.StartRecording(AudioBusId.Master, new AudioRecordingOptions { MaxFrames = 0 })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioMixer.StartRecording(AudioBusId.Master, new AudioRecordingOptions { MaxFrames = int.MaxValue })
        );
        Assert.Throws<ArgumentException>(() => new AudioRecording(0));
    }

    [Fact]
    public void CallsWithoutAWorldReportNativeFailuresAndDisposeGuardsAllMethods()
    {
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StartRecording(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => new AudioVoice(1).StartRecording());
        var session = new AudioInputSession(1);
        Assert.Throws<InvalidOperationException>(() => session.StartRecording());
        Assert.Throws<InvalidOperationException>(() => session.Dispose());
        Assert.Throws<ObjectDisposedException>(() => session.StartRecording());
        var recording = new AudioRecording(1);
        Assert.Throws<InvalidOperationException>(() => recording.Format);
        Assert.Throws<InvalidOperationException>(() => recording.Status);
        Assert.Throws<InvalidOperationException>(() => recording.Paused = true);
        Assert.Throws<InvalidOperationException>(() => recording.Stop());
        Assert.Throws<InvalidOperationException>(() => recording.Finish());
        Assert.Throws<InvalidOperationException>(() => recording.Dispose());
        recording.Dispose();
        Assert.Throws<ObjectDisposedException>(() => recording.Format);
        Assert.Throws<ObjectDisposedException>(() => recording.Status);
        Assert.Throws<ObjectDisposedException>(() => recording.Paused = false);
        Assert.Throws<ObjectDisposedException>(() => recording.Stop());
        Assert.Throws<ObjectDisposedException>(() => recording.Finish());
    }
}
