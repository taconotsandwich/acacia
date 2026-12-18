namespace Acacia.Engine.Audio;

/// <summary>
/// Requested and effective buffering at the device sample rate. Null means unknown or inapplicable; zero is a known
/// value.
/// </summary>
public readonly record struct AudioStreamBuffering(
    uint? RequestedFrames,
    ulong? RequestedLatencyNanos,
    uint? CallbackFrames,
    uint? MaximumFrames,
    uint? TargetFrames,
    uint? PrebufferFrames,
    uint? MinimumRequestFrames,
    uint? FragmentFrames,
    ulong? DeviceLatencyNanos
)
{
    internal static AudioStreamBuffering FromNative(FfiAudioStreamBuffering value) =>
        new(
            Read(value.Present, 1, value.RequestedFrames),
            Read(value.Present, 2, value.RequestedLatencyNanos),
            Read(value.Present, 4, value.CallbackFrames),
            Read(value.Present, 8, value.MaximumFrames),
            Read(value.Present, 16, value.TargetFrames),
            Read(value.Present, 32, value.PrebufferFrames),
            Read(value.Present, 64, value.MinimumRequestFrames),
            Read(value.Present, 128, value.FragmentFrames),
            Read(value.Present, 256, value.DeviceLatencyNanos)
        );

    private static T? Read<T>(uint present, uint bit, T value)
        where T : struct => (present & bit) == 0 ? null : value;
}
