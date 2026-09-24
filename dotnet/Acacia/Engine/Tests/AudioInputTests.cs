using System.Runtime.InteropServices;

using Xunit;

namespace Acacia.Engine.Tests;

public class AudioInputTests
{
    private static int Offset<T>(string field) => Marshal.OffsetOf<T>(field).ToInt32();

    [Fact]
    public void FfiAudioInputFormat_MatchesNativeLayout()
    {
        Assert.Equal(16, Marshal.SizeOf<FfiAudioInputFormat>());
        Assert.Equal(0, Offset<FfiAudioInputFormat>(nameof(FfiAudioInputFormat.DeviceSampleRate)));
        Assert.Equal(4, Offset<FfiAudioInputFormat>(nameof(FfiAudioInputFormat.DeviceChannels)));
        Assert.Equal(8, Offset<FfiAudioInputFormat>(nameof(FfiAudioInputFormat.SampleRate)));
        Assert.Equal(12, Offset<FfiAudioInputFormat>(nameof(FfiAudioInputFormat.Channels)));
    }

    [Fact]
    public void FfiAudioInputPosition_MatchesNativeLayout()
    {
        Assert.Equal(24, Marshal.SizeOf<FfiAudioInputPosition>());
        Assert.Equal(0, Offset<FfiAudioInputPosition>(nameof(FfiAudioInputPosition.Captured)));
        Assert.Equal(8, Offset<FfiAudioInputPosition>(nameof(FfiAudioInputPosition.Consumed)));
        Assert.Equal(16, Offset<FfiAudioInputPosition>(nameof(FfiAudioInputPosition.DspSample)));
    }

    [Fact]
    public void FfiAudioInputDiagnostics_MatchesNativeLayout()
    {
        Assert.Equal(32, Marshal.SizeOf<FfiAudioInputDiagnostics>());
        Assert.Equal(0, Offset<FfiAudioInputDiagnostics>(nameof(FfiAudioInputDiagnostics.OverflowFrames)));
        Assert.Equal(8, Offset<FfiAudioInputDiagnostics>(nameof(FfiAudioInputDiagnostics.Overflows)));
        Assert.Equal(16, Offset<FfiAudioInputDiagnostics>(nameof(FfiAudioInputDiagnostics.MonitorOverflowFrames)));
        Assert.Equal(24, Offset<FfiAudioInputDiagnostics>(nameof(FfiAudioInputDiagnostics.MonitorUnderrunFrames)));
    }

    [Fact]
    public void Options_DefaultLikeTheRustOptions()
    {
        var input = new AudioInputOptions();
        Assert.Null(input.Device);
        Assert.Equal((ushort)1, input.Channels);
        Assert.Null(input.SampleRate);
        Assert.Equal(500u, input.LatencyMs);
        Assert.Equal(0u, input.BufferSize);

        var monitor = new AudioInputMonitorOptions();
        Assert.Equal(AudioBusId.Master, monitor.Bus);
        Assert.Equal(1f, monitor.Volume);
        Assert.Equal((byte)128, monitor.Priority);
        Assert.Equal(AudioFade.Immediate, monitor.FadeIn);
        Assert.Equal(20u, monitor.LatencyMs);
    }

    [Fact]
    public void Start_BadOptions_ThrowBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioInput.Start(new AudioInputOptions { Channels = 9 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioInput.Start(new AudioInputOptions { SampleRate = 0 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioInput.Start(new AudioInputOptions { LatencyMs = 0 }));
        Assert.Throws<ArgumentException>(() => AudioInput.Start(new AudioInputOptions { Device = "" }));
        Assert.Throws<ArgumentException>(() => AudioInput.Start(new AudioInputOptions { Device = "   " }));
    }

    [Fact]
    public void Monitor_BadOptions_ThrowBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioInput.Monitor(new AudioInputMonitorOptions { Volume = -1f }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioInput.Monitor(new AudioInputMonitorOptions { Volume = float.NaN }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioInput.Monitor(new AudioInputMonitorOptions { LatencyMs = 0 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioInput.Monitor(new AudioInputMonitorOptions { FadeIn = new AudioFade { Seconds = -1f } }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioInput.Monitor(new AudioInputMonitorOptions { FadeIn = new AudioFade { Shape = (FadeShape)9 } }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioInput.StopMonitor(new AudioFade { Shape = (FadeShape)9 }));
    }

    [Fact]
    public void WithoutAWorld_EveryCallThrows()
    {
        Assert.Throws<InvalidOperationException>(() => AudioInput.Permission);
        Assert.Throws<InvalidOperationException>(AudioInput.RequestPermission);
        Assert.Throws<InvalidOperationException>(() => AudioInput.Start(new AudioInputOptions()));
        Assert.Throws<InvalidOperationException>(() => AudioInput.Start(new AudioInputOptions { Device = "core:mic", SampleRate = 44_100 }));
        Assert.Throws<InvalidOperationException>(AudioInput.Stop);
        Assert.Throws<InvalidOperationException>(() => AudioInput.IsCapturing);
        Assert.Throws<InvalidOperationException>(() => AudioInput.Format);
        Assert.Throws<InvalidOperationException>(() => AudioInput.AvailableFrames);
        Assert.Throws<InvalidOperationException>(() => AudioInput.Read(new float[16]));
        Assert.Throws<InvalidOperationException>(() => AudioInput.Read(Span<float>.Empty));
        Assert.Throws<InvalidOperationException>(() => AudioInput.Position);
        Assert.Throws<InvalidOperationException>(() => AudioInput.Diagnostics);
        Assert.Throws<InvalidOperationException>(() => AudioInput.Error);
        Assert.Throws<InvalidOperationException>(() => AudioInput.Monitor(new AudioInputMonitorOptions()));
        Assert.Throws<InvalidOperationException>(() => AudioInput.StopMonitor());
        Assert.Throws<InvalidOperationException>(() => AudioInput.MonitorVoice);
    }
}
