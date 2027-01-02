namespace Acacia.Engine.Audio;

public readonly record struct AudioRecordingStatus(
    ulong Frames,
    ulong MaxFrames,
    ulong DroppedFrames,
    long Discontinuities,
    bool Paused,
    bool Finished,
    bool LimitReached
)
{
    internal static AudioRecordingStatus FromNative(FfiAudioRecordingStatus value) =>
        new(
            value.Frames,
            value.MaxFrames,
            value.DroppedFrames,
            (long)value.Discontinuities,
            value.Paused != 0,
            value.Finished != 0,
            value.LimitReached != 0
        );
}
