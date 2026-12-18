using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioVoiceMonitorTests
{
    [Fact]
    public void MonitorStatusPreservesClockWidthAndTerminalReason()
    {
        ulong sample = (1UL << 40) + 7;
        var status = AudioVoiceStatus.FromNative(
            new FfiAudioVoiceStatus
            {
                DspSample = sample,
                PositionSeconds = 0.25,
                PlayedSeconds = 12.5,
                DroppedMarkers = 123,
                State = (byte)AudioRenderState.Evicted,
                Sustaining = 1,
            }
        );
        Assert.Equal(AudioRenderState.Evicted, status.State);
        Assert.True(status.IsTerminal);
        Assert.Equal(sample, status.DspSample);
        Assert.Equal(0.25, status.PositionSeconds);
        Assert.Equal(12.5, status.PlayedSeconds);
        Assert.Equal(123UL, status.DroppedMarkers);
        Assert.True(status.Sustaining);
        Assert.False((status with { State = AudioRenderState.Scheduled }).IsTerminal);
        var virtualized = AudioVoiceStatus.FromNative(
            new FfiAudioVoiceStatus { State = (byte)AudioRenderState.Virtualized, PositionSeconds = 0.5 }
        );
        Assert.False(virtualized.IsTerminal);
        Assert.Equal(AudioRenderState.Virtualized, virtualized.State);
        Assert.Equal(0.5, virtualized.PositionSeconds);
        Assert.Equal(40, Marshal.SizeOf<FfiAudioVoiceStatus>());
        Assert.Equal(16, Marshal.SizeOf<FfiAudioVoiceMarker>());
    }

    [Fact]
    public void MissingVoicesAndMalformedStatusesAreRejected()
    {
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).GetMonitor());
        Assert.Throws<InvalidOperationException>(() => new AudioVoice(99).GetMonitor());
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioVoiceStatus.FromNative(new FfiAudioVoiceStatus { State = 255 })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioVoiceStatus.FromNative(new FfiAudioVoiceStatus { PositionSeconds = double.NaN })
        );
    }
}
