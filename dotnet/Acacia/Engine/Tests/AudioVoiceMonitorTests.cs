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
        var native = new FfiAudioVoiceStatus
        {
            DspSample = sample,
            PositionSeconds = 0.25,
            PlayedSeconds = 12.5,
            DroppedMarkers = 123,
            State = (byte)AudioRenderState.Evicted,
            Sustaining = 1,
        };
        var status = AudioVoiceStatus.FromNative(native);
        Assert.Equal(new AudioVoiceStatus(AudioRenderState.Evicted, sample), status);
        Assert.True(status.IsTerminal);
        Assert.Equal(0.25, AudioVoiceMonitor.PositionOf(native));
        Assert.Equal(12.5, AudioVoiceMonitor.PlayedOf(native));
        Assert.True(AudioVoiceMonitor.SustainingOf(native));
        Assert.False(AudioVoiceMonitor.SustainingOf(native with { Sustaining = 0 }));
        Assert.False((status with { State = AudioRenderState.Scheduled }).IsTerminal);
        var virtualized = AudioVoiceStatus.FromNative(native with { State = (byte)AudioRenderState.Virtualized });
        Assert.False(virtualized.IsTerminal);
        Assert.Equal(AudioRenderState.Virtualized, virtualized.State);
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
            AudioVoiceMonitor.PositionOf(new FfiAudioVoiceStatus { PositionSeconds = double.NaN })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioVoiceMonitor.PlayedOf(new FfiAudioVoiceStatus { PlayedSeconds = -1 })
        );
        Assert.Throws<InvalidOperationException>(() =>
            AudioVoiceMonitor.SustainingOf(new FfiAudioVoiceStatus { Sustaining = 2 })
        );
    }
}
