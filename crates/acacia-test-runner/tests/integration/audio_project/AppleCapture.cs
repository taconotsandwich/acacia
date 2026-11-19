using Acacia.Engine;
using Acacia.Testing;

internal sealed class AppleCapture : IDisposable
{
    internal AudioInputSession Session { get; }
    private readonly AudioInputFormat format;
    private readonly float[] pcm = new float[1024];
    private AudioRecording? recording;
    private AudioPcmRead? last;
    private int frames;
    private int discontinuities;

    internal AppleCapture()
    {
        using AudioMemory memory = AudioMemory.FromRuntime();
        Session = AudioInput.Open(new AudioInputOptions { Channels = 1, SampleRate = 48_000 }, memory);
        try {
            format = Session.Format ?? throw new InvalidOperationException("Capture format is missing");
            Expect.Equal((ushort)1, format.Channels);
            Expect.Equal(48_000u, format.SampleRate);
            recording = Session.StartRecording(new AudioRecordingOptions { MaxFrames = 16_000 });
        }
        catch { Session.Dispose(); throw; }
    }

    internal void Drain()
    {
        for (int block = 0; block < 32; block++) {
            AudioPcmRead read = Session.Read(pcm);
            if (read.Frames == 0) break;
            Expect.Equal(48_000u, read.DspSampleRate);
            for (int frame = 0; frame < read.Frames; frame++) Expect.True(float.IsFinite(pcm[frame]));
            if (last is { } previous) {
                ulong sourceFrames = (ulong)previous.Frames * format.CaptureSampleRate / format.SampleRate;
                Expect.True(read.SourceFrame >= previous.SourceFrame + sourceFrames);
                Expect.True(read.HostTimeNanos >= previous.HostTimeNanos);
            }
            frames += read.Frames;
            if (read.Discontinuous) discontinuities++;
            last = read;
        }
    }

    internal bool Ready(ulong after) => Session.IsCapturing && !Session.IsSuspended && Session.Error is null
        && last is { } read && read.SourceFrame >= after + 512;

    internal bool RecordingReady => recording is not null && recording.Status.Frames >= 2048;

    internal void FinishRecording(TestContext test)
    {
        AudioRecordedClip take = recording!.Finish();
        recording.Dispose();
        recording = null;
        using (take.Clip) {
            Expect.True(take.Status.Finished && take.Status.Frames >= 2048);
            Expect.Equal(0ul, take.Status.DroppedFrames);
            Expect.Equal(take.Status.Frames * format.CaptureChannels * 4, take.Clip.Asset.SampleBytes);
            test.Observe("input_recording", new Dictionary<string, object?> {
                ["frames"] = take.Status.Frames, ["channels"] = format.CaptureChannels,
                ["sample_rate"] = format.CaptureSampleRate, ["dropped_frames"] = take.Status.DroppedFrames,
                ["finished"] = take.Status.Finished,
            });
        }
    }

    internal void Observe(TestContext test, string phase)
    {
        AudioPcmRead read = last ?? throw new InvalidOperationException("Capture never delivered PCM");
        if (OperatingSystem.IsIOS()) {
            Expect.Equal(new AudioInputProcessingStatus(AudioInputProcessingState.Disabled,
                AudioInputProcessingState.Disabled, AudioInputProcessingState.Disabled), Session.ProcessingStatus!.Value);
        }
        test.Observe("input", new Dictionary<string, object?> {
            ["phase"] = phase, ["frames"] = frames, ["source_frame"] = read.SourceFrame,
            ["host_time_nanos"] = read.HostTimeNanos, ["dsp_sample"] = read.DspSample,
            ["discontinuities"] = discontinuities, ["suspended"] = Session.IsSuspended,
            ["device_id"] = format.DeviceId, ["device_name"] = format.DeviceName,
            ["capture_sample_rate"] = format.CaptureSampleRate, ["capture_channels"] = format.CaptureChannels,
            ["overflow_frames"] = Session.Diagnostics.OverflowFrames,
            ["raw_processing_verified"] = OperatingSystem.IsIOS(),
        });
    }

    internal void Stop()
    {
        recording?.Dispose();
        recording = null;
        Session.Stop();
        Expect.False(Session.IsCapturing);
        Expect.True(Session.Format is null);
    }

    public void Dispose()
    {
        recording?.Dispose();
        recording = null;
        Session.Dispose();
    }
}
