namespace Acacia.Engine.Audio;

/// <summary>Resident sample payloads, counted once per shared allocation. DSP,
/// metadata and separately bounded stream/recording buffers are excluded.
/// PeakBytes includes admitted decode reservations and their headroom.</summary>
public readonly record struct AudioSampleMemory(
    ulong LimitBytes,
    ulong PcmBytes,
    ulong EncodedBytes,
    ulong PeakBytes,
    ulong RejectedAllocations
)
{
    public ulong ResidentBytes => checked(PcmBytes + EncodedBytes);

    internal static AudioSampleMemory FromNative(FfiAudioSampleMemory value) =>
        new(value.LimitBytes, value.PcmBytes, value.EncodedBytes, value.PeakBytes, value.RejectedAllocations);
}
