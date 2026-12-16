namespace Acacia.Engine;

internal sealed unsafe partial class AudioCommandReplay
{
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
}
