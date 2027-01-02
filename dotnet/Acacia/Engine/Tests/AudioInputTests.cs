using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioInputTests
{
    [Fact]
    public void InputReadMetadataPreservesNativeClockPrecision()
    {
        Assert.Equal(48, Marshal.SizeOf<FfiAudioPcmRead>());
        Assert.Equal(8, Offset<FfiAudioPcmRead>(nameof(FfiAudioPcmRead.HostTimeNanos)));
        Assert.Equal(16, Offset<FfiAudioPcmRead>(nameof(FfiAudioPcmRead.DspSample)));
        Assert.Equal(24, Offset<FfiAudioPcmRead>(nameof(FfiAudioPcmRead.DroppedFrames)));
        Assert.Equal(32, Offset<FfiAudioPcmRead>(nameof(FfiAudioPcmRead.Frames)));
        Assert.Equal(40, Offset<FfiAudioPcmRead>(nameof(FfiAudioPcmRead.Discontinuous)));
        Assert.Equal(41, Offset<FfiAudioPcmRead>(nameof(FfiAudioPcmRead.TimestampSource)));
    }

    private static int Offset<T>(string field) => Marshal.OffsetOf<T>(field).ToInt32();

    [Fact]
    public void FfiAudioInputFormat_MatchesNativeLayout()
    {
        Assert.Equal(72, Marshal.SizeOf<FfiAudioInputFormat>());
        Assert.Equal(24, Offset<FfiAudioInputFormat>(nameof(FfiAudioInputFormat.Buffering)));
        Assert.Equal(0, Offset<FfiAudioInputFormat>(nameof(FfiAudioInputFormat.DeviceSampleRate)));
        Assert.Equal(4, Offset<FfiAudioInputFormat>(nameof(FfiAudioInputFormat.DeviceChannels)));
        Assert.Equal(8, Offset<FfiAudioInputFormat>(nameof(FfiAudioInputFormat.CaptureSampleRate)));
        Assert.Equal(12, Offset<FfiAudioInputFormat>(nameof(FfiAudioInputFormat.CaptureChannels)));
        Assert.Equal(16, Offset<FfiAudioInputFormat>(nameof(FfiAudioInputFormat.SampleRate)));
        Assert.Equal(20, Offset<FfiAudioInputFormat>(nameof(FfiAudioInputFormat.Channels)));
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
        Assert.Null(input.SourceChannel);
        Assert.Null(input.SampleRate);
        Assert.Equal(500, input.LatencyMs);
        Assert.Equal(0, input.BufferSize);

        var monitor = new AudioInputMonitorOptions();
        Assert.Equal(AudioBusId.Master, monitor.Bus);
        Assert.Equal(1f, monitor.Volume);
        Assert.Equal(new AudioPriority(128), monitor.Priority);
        Assert.Equal(AudioFade.Immediate, monitor.FadeIn);
        Assert.Equal(20, monitor.LatencyMs);
        Assert.Equal(new AudioInputDriftOptions(), monitor.Drift);
    }

    [Fact]
    public void Start_BadOptions_ThrowBeforeNativeCall()
    {
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioInput.Open(new AudioInputOptions { Channels = 65 }, null!)
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioInput.Open(new AudioInputOptions { SourceChannel = 64 }, null!)
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioInput.Open(new AudioInputOptions { SampleRate = 0 }, null!)
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioInput.Open(new AudioInputOptions { LatencyMs = 0 }, null!)
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioInput.Open(new AudioInputOptions { LatencyMs = -1 }, null!)
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioInput.Open(new AudioInputOptions { Channels = -1 }, null!)
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioInput.Open(new AudioInputOptions { BufferSize = -1 }, null!)
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioInput.Open(new AudioInputOptions { Device = "" }, null!)
        );
        Assert.Throws<ArgumentException>(() => AudioInput.Open(new AudioInputOptions { Device = "   " }, null!));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioInput.Open(new AudioInputOptions { Processing = new((AudioInputProcessingMode)4, 0, 0) }, null!)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioInput.Open(new AudioInputOptions { Processing = new(0, (AudioInputProcessingMode)4, 0) }, null!)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioInput.Open(new AudioInputOptions { Processing = new(0, 0, (AudioInputProcessingMode)4) }, null!)
        );
    }

    [Fact]
    public void OpenRequiresAnOwnedMemoryHandle()
    {
        Assert.Throws<ArgumentNullException>(() => AudioInput.Open(new(), null!));
        var memory = AudioMemory.Create();
        memory.Dispose();
        Assert.Throws<ObjectDisposedException>(() => AudioInput.Open(new(), memory));
    }

    [Fact]
    public void Monitor_BadOptions_ThrowBeforeNativeCall()
    {
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            new AudioInputSession(1).Monitor(new AudioInputMonitorOptions { Volume = -1f })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            new AudioInputSession(1).Monitor(new AudioInputMonitorOptions { Volume = float.NaN })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            new AudioInputSession(1).Monitor(new AudioInputMonitorOptions { LatencyMs = 0 })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new AudioInputSession(1).Monitor(new AudioInputMonitorOptions { FadeIn = new AudioFade { Seconds = -1f } })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new AudioInputSession(1).Monitor(
                new AudioInputMonitorOptions { FadeIn = new AudioFade { Shape = (CurveShape)9 } }
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new AudioInputSession(1).StopMonitor(new AudioFade { Shape = (CurveShape)9 })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            new AudioInputSession(1).StopMonitor(new AudioFade { Seconds = -1f })
        );
        foreach (float value in new[] { float.NaN, float.PositiveInfinity, 0f, 10_001f })
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                new AudioInputSession(1).Monitor(
                    new AudioInputMonitorOptions { Drift = new AudioInputDriftOptions { MaxCorrectionPpm = value } }
                )
            );
        foreach (float value in new[] { float.NaN, float.PositiveInfinity, 0f, 61f })
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                new AudioInputSession(1).Monitor(
                    new AudioInputMonitorOptions { Drift = new AudioInputDriftOptions { ResponseSeconds = value } }
                )
            );
    }

    [Fact]
    public void WithoutAWorld_EveryCallThrows()
    {
        Assert.Throws<InvalidOperationException>(() => AudioInput.Permission);
        Assert.Throws<InvalidOperationException>(AudioInput.RequestPermission);
        using AudioMemory memory = AudioMemory.Create();
        Assert.Throws<InvalidOperationException>(() => AudioInput.Open(new AudioInputOptions(), memory));
        foreach (ushort channels in new ushort[] { 9, 12, 64 })
            Assert.Throws<InvalidOperationException>(() =>
                AudioInput.Open(new AudioInputOptions { Channels = channels }, memory)
            );
        Assert.Throws<InvalidOperationException>(() =>
            AudioInput.Open(new AudioInputOptions { Device = "core:mic", SampleRate = 44_100 }, memory)
        );
        Assert.Throws<InvalidOperationException>(new AudioInputSession(1).Stop);
        Assert.Throws<InvalidOperationException>(AudioInput.CloseAll);
        Assert.Throws<InvalidOperationException>(() => AudioInput.PermissionError);
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).IsCapturing);
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).IsSuspended);
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).Format);
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).AvailableFrames);
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).Read(new float[16]));
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).Read(Span<float>.Empty));
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).Position);
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).Diagnostics);
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).Error);
        Assert.Throws<InvalidOperationException>(() =>
            new AudioInputSession(1).Monitor(new AudioInputMonitorOptions())
        );
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).StopMonitor());
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).MonitorVoice);
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).MonitorDrift);
        Assert.Throws<InvalidOperationException>(() => new AudioInputSession(1).ProcessingStatus);
    }

    [Fact]
    public void DriftStatusMatchesNativeLayout()
    {
        Assert.Equal(16, Marshal.SizeOf<FfiAudioInputDriftStatus>());
        Assert.Equal(0, Offset<FfiAudioInputDriftStatus>(nameof(FfiAudioInputDriftStatus.CorrectionPpm)));
        Assert.Equal(4, Offset<FfiAudioInputDriftStatus>(nameof(FfiAudioInputDriftStatus.BufferedFrames)));
        Assert.Equal(8, Offset<FfiAudioInputDriftStatus>(nameof(FfiAudioInputDriftStatus.TargetFrames)));
        Assert.Equal(12, Offset<FfiAudioInputDriftStatus>(nameof(FfiAudioInputDriftStatus.Limited)));
    }

    [Fact]
    public void ProcessingCapabilitiesAndStatusUseSeparateNativeRecords()
    {
        Assert.Equal(3, Marshal.SizeOf<FfiAudioInputProcessingCapabilities>());
        Assert.Equal(3, Marshal.SizeOf<FfiAudioInputProcessingStatus>());
        Assert.Equal(
            2,
            Offset<FfiAudioInputProcessingStatus>(nameof(FfiAudioInputProcessingStatus.AutomaticGainControl))
        );
        var capabilities = AudioInput.ProcessingCapabilities;
        Assert.False(capabilities.EchoCancellation);
        Assert.False(capabilities.NoiseSuppression);
        Assert.False(capabilities.AutomaticGainControl);
    }

    [Fact]
    public void SessionLossCallbacksFilterByIdentityAndDisposedSessionsRejectReads()
    {
        AudioEventDispatcher.ResetForPlayExit();
        var first = new AudioInputSession(41);
        var second = new AudioInputSession(42);
        int firstLosses = 0,
            secondLosses = 0;
        using var left = first.OnDeviceLost(() => firstLosses++);
        using var right = second.OnDeviceLost(() => secondLosses++);
        EngineEventDispatcher.DispatchRecord(
            new FfiEngineEvent
            {
                EventId = EngineEventId.AudioInputDeviceLost,
                Phase = (byte)EngineEventPhase.End,
                SourceId = 42,
            },
            ReadOnlySpan<byte>.Empty
        );
        Assert.Equal(0, firstLosses);
        Assert.Equal(1, secondLosses);
        Assert.Throws<InvalidOperationException>(first.Dispose);
        first.Dispose();
        Assert.Throws<ObjectDisposedException>(() => first.Read(new float[8]));
        Assert.Throws<ObjectDisposedException>(() => first.Format);
        Assert.Throws<ObjectDisposedException>(() => first.OnDeviceLost(() => { }));
        AudioEventDispatcher.ResetForPlayExit();
    }
}
