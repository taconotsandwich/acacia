using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed unsafe partial class AudioCommandReplay : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    private AudioCommandReplay(ulong handle) => _handle = handle;

    public static AudioCommandReplay Create(AudioCommandCaptureLog log, AudioMemory memory)
    {
        ArgumentNullException.ThrowIfNull(log);
        ArgumentNullException.ThrowIfNull(memory);
        ulong memoryHandle = memory.RequireHandle();
        ulong nativeLog;
        fixed (byte* bytes = log.Json)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_log_import(
                    memoryHandle,
                    (IntPtr)bytes,
                    (ulong)log.Json.Length,
                    (IntPtr)(&nativeLog)
                ),
                "Command log import failed"
            );
        }
        try
        {
            ulong handle;
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_create(memoryHandle, nativeLog, (IntPtr)(&handle)),
                "Command replay creation failed"
            );
            return new(handle);
        }
        finally
        {
            AudioInterop.Check(NativeMethods.acacia_audio_command_log_release(nativeLog), "Command log release failed");
        }
    }

    private ulong RequireHandle()
    {
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
        return _handle;
    }

    public AudioCommandReplayProgress Progress
    {
        get
        {
            FfiAudioCommandReplayProgress value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_get_progress(RequireHandle(), (IntPtr)(&value)),
                "Command replay progress read failed"
            );
            return new(value.PositionFrames, value.TotalFrames, value.SampleRate, value.Channels, value.Finished != 0);
        }
    }

    public uint SampleRate => Progress.SampleRate;
    public ushort Channels => Progress.Channels;
    public ulong PositionFrames => Progress.PositionFrames;
    public ulong TotalFrames => Progress.TotalFrames;
    public bool IsFinished => Progress.Finished;

    public int Render(Span<float> interleaved)
    {
        ulong handle = RequireHandle();
        uint frames;
        fixed (float* samples = interleaved)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_render(
                    handle,
                    (IntPtr)samples,
                    (uint)interleaved.Length,
                    (IntPtr)(&frames)
                ),
                "Command replay rendering failed"
            );
        }
        return checked((int)frames);
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_release(_handle),
                "Command replay release failed"
            );
    }

    public AudioLoudnessSnapshot? Loudness(ulong analyzer)
    {
        FfiAudioLoudnessSnapshot value;
        return HasValue(
            NativeMethods.acacia_audio_command_replay_get_loudness(RequireHandle(), analyzer, (IntPtr)(&value))
        )
            ? AudioAnalysisRead.Loudness(value)
            : null;
    }

    public AudioEnvelopeSnapshot? Envelope(ulong analyzer)
    {
        FfiAudioEnvelopeSnapshot value;
        return HasValue(
            NativeMethods.acacia_audio_command_replay_get_envelope(RequireHandle(), analyzer, (IntPtr)(&value))
        )
            ? new AudioEnvelopeSnapshot(value.Level, value.SampleRate, value.DspSample, value.Sequence)
            : null;
    }

    public AudioOnsetSnapshot? Onset(ulong analyzer)
    {
        FfiAudioOnsetSnapshot value;
        return HasValue(
            NativeMethods.acacia_audio_command_replay_get_onset(RequireHandle(), analyzer, (IntPtr)(&value))
        )
            ? new AudioOnsetSnapshot(
                value.Flux,
                value.Threshold,
                value.Rms,
                value.SampleRate,
                value.DspSample,
                value.Sequence,
                value.OnsetCount,
                value.LastOnsetSample,
                value.DroppedEvents
            )
            : null;
    }

    public AudioOnsetEvent? PollOnset(ulong analyzer)
    {
        FfiAudioOnsetEvent value;
        return HasValue(
            NativeMethods.acacia_audio_command_replay_poll_onset(RequireHandle(), analyzer, (IntPtr)(&value))
        )
            ? new AudioOnsetEvent(value.DspSample, value.Strength, value.SampleRate)
            : null;
    }

    public bool ReadSpectrum(ulong analyzer, AudioSpectrumSnapshot snapshot)
    {
        ulong handle = RequireHandle();
        return AudioAnalysisRead.ReadSpectrum(analyzer, snapshot, (id, header, magnitudes, phases, capacity) =>
            NativeMethods.acacia_audio_command_replay_read_spectrum(handle, id, header, magnitudes, phases, capacity)
        );
    }

    public bool ReadConstantQ(ulong analyzer, AudioConstantQSnapshot snapshot)
    {
        ulong handle = RequireHandle();
        return AudioAnalysisRead.ReadConstantQ(analyzer, snapshot, (id, header, magnitudes, phases, capacity) =>
            NativeMethods.acacia_audio_command_replay_read_constant_q(handle, id, header, magnitudes, phases, capacity)
        );
    }

    public bool ReadLoudnessHistogram(ulong analyzer, AudioLoudnessHistogram histogram)
    {
        ulong handle = RequireHandle();
        return AudioAnalysisRead.ReadLoudnessHistogram(analyzer, histogram, (id, header, counts, capacity) =>
            NativeMethods.acacia_audio_command_replay_read_loudness_histogram(handle, id, header, counts, capacity)
        );
    }

    private static bool HasValue(int status) =>
        status switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException(NativeErrors.Describe("Replay result read failed")),
        };

    public AudioPcmFormat? PcmFormat(ulong analyzer)
    {
        FfiAudioPcmFormat value;
        return HasValue(
            NativeMethods.acacia_audio_command_replay_get_pcm_format(RequireHandle(), analyzer, (IntPtr)(&value))
        )
            ? new AudioPcmFormat(value.SampleRate, value.Channels)
            : null;
    }

    public AudioPcmStatus? PcmStatus(ulong analyzer)
    {
        FfiAudioPcmStatus value;
        return HasValue(
            NativeMethods.acacia_audio_command_replay_get_pcm_status(RequireHandle(), analyzer, (IntPtr)(&value))
        )
            ? new AudioPcmStatus(value.AvailableFrames, value.DroppedFrames, value.Finished != 0)
            : null;
    }

    public AudioPcmRead ReadPcm(ulong analyzer, Span<float> destination)
    {
        ulong handle = RequireHandle();
        FfiAudioPcmRead read;
        fixed (float* samples = destination)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_read_pcm(
                    handle,
                    analyzer,
                    (IntPtr)samples,
                    (uint)destination.Length,
                    (IntPtr)(&read)
                ),
                "Replay PCM read failed"
            );
        }
        return AudioPcmRead.FromNative(read);
    }

    public AudioRecordingStatus? RecordingStatus(ulong analyzer)
    {
        FfiAudioRecordingStatus value;
        return HasValue(
            NativeMethods.acacia_audio_command_replay_get_recording_status(RequireHandle(), analyzer, (IntPtr)(&value))
        )
            ? AudioRecordingStatus.FromNative(value)
            : null;
    }

    public AudioRecordedClip TakeRecording(ulong analyzer)
    {
        byte* id = stackalloc byte[16];
        ulong handle;
        FfiAudioRecordingStatus status;
        AudioInterop.Check(
            NativeMethods.acacia_audio_command_replay_take_recording(
                RequireHandle(),
                analyzer,
                (IntPtr)id,
                (IntPtr)(&handle),
                (IntPtr)(&status)
            ),
            "Replay recording export failed"
        );
        return new(AudioClipAsset.FromNative(id, handle), AudioRecordingStatus.FromNative(status));
    }

    public AudioCaptureStatus ExportCapture(ulong analyzer, string path)
    {
        ulong handle = RequireHandle();
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(path, nameof(path));
        FfiAudioCaptureStatus status;
        fixed (byte* data = bytes)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_export_capture(
                    handle,
                    analyzer,
                    (IntPtr)data,
                    bytes.Length,
                    (IntPtr)(&status)
                ),
                "Replay file export failed"
            );
        }
        return new(
            status.Frames,
            status.DroppedFrames,
            status.Paused != 0,
            status.Finished != 0,
            status.HasError != 0 ? NativeErrors.Describe("Replay file export failed") : null
        );
    }
}
