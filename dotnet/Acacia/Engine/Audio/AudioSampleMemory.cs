namespace Acacia.Engine.Audio;

/// <summary>Resident sample payloads, counted once per shared allocation. DSP,
/// metadata and separately bounded stream/recording buffers are excluded.
/// PeakBytes includes admitted decode reservations and their headroom.</summary>
public readonly record struct AudioSampleMemory(
    long LimitBytes,
    long PcmBytes,
    long EncodedBytes,
    long PeakBytes,
    ulong RejectedAllocations
)
{
    public long ResidentBytes => checked(PcmBytes + EncodedBytes);

    internal static AudioSampleMemory FromNative(FfiAudioSampleMemory value) =>
        new(
            (long)value.LimitBytes,
            (long)value.PcmBytes,
            (long)value.EncodedBytes,
            (long)value.PeakBytes,
            value.RejectedAllocations
        );
}
