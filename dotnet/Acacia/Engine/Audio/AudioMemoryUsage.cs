namespace Acacia.Engine.Audio;

/// <summary>Admitted storage and preparation headroom, excluding allocator,
/// OS and plugin internals. This is not process memory usage.</summary>
public readonly record struct AudioMemoryUsage(
    ulong LimitBytes,
    ulong ReservedBytes,
    ulong PeakBytes,
    ulong RejectedAllocations
)
{
    internal static AudioMemoryUsage FromNative(FfiAudioMemoryUsage value) =>
        new(value.LimitBytes, value.ReservedBytes, value.PeakBytes, value.RejectedAllocations);
}
