namespace Acacia.Engine.Audio;

/// <summary>Admitted storage and preparation headroom, excluding allocator,
/// OS and plugin internals. This is not process memory usage.</summary>
/// <param name="LimitBytes">The bytes the limit allows; <see cref="long.MaxValue"/> without a limit.</param>
public readonly record struct AudioMemoryUsage(
    long LimitBytes,
    long ReservedBytes,
    long PeakBytes,
    ulong RejectedAllocations
)
{
    internal static AudioMemoryUsage FromNative(FfiAudioMemoryUsage value) =>
        new(
            AudioInspectionLimitConverter.FromNative(value.LimitBytes),
            (long)value.ReservedBytes,
            (long)value.PeakBytes,
            value.RejectedAllocations
        );
}
