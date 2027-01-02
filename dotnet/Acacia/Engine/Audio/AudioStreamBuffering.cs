namespace Acacia.Engine.Audio;

/// <summary>
/// Requested and effective buffering at the device sample rate. Null means unknown or inapplicable; zero is a known
/// value.
/// </summary>
public readonly record struct AudioStreamBuffering(
    int? RequestedFrames,
    long? RequestedLatencyNanos,
    int? CallbackFrames,
    int? MaximumFrames,
    int? TargetFrames,
    int? PrebufferFrames,
    int? MinimumRequestFrames,
    int? FragmentFrames,
    ulong? DeviceLatencyNanos
)
{
    internal static AudioStreamBuffering FromNative(FfiAudioStreamBuffering value) =>
        new(
            (int?)Read(value.Present, 1, value.RequestedFrames),
            (long?)Read(value.Present, 2, value.RequestedLatencyNanos),
            (int?)Read(value.Present, 4, value.CallbackFrames),
            (int?)Read(value.Present, 8, value.MaximumFrames),
            (int?)Read(value.Present, 16, value.TargetFrames),
            (int?)Read(value.Present, 32, value.PrebufferFrames),
            (int?)Read(value.Present, 64, value.MinimumRequestFrames),
            (int?)Read(value.Present, 128, value.FragmentFrames),
            Read(value.Present, 256, value.DeviceLatencyNanos)
        );

    private static T? Read<T>(uint present, uint bit, T value)
        where T : struct => (present & bit) == 0 ? null : value;
}
