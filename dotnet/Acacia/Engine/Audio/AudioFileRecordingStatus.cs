namespace Acacia.Engine.Audio;

/// <summary>
/// DroppedFrames counts gaps before saved spans. QueueDroppedFrames includes trailing queue loss and overlaps it; do
/// not add them. At LimitReached it can include audio beyond the saved prefix; use the timeline's span gaps to assess
/// that prefix.
/// </summary>
public readonly record struct AudioFileRecordingStatus(
    ulong Frames,
    ulong MaxFrames,
    ulong DroppedFrames,
    ulong QueueDroppedFrames,
    long Discontinuities,
    bool Finished,
    bool LimitReached,
    string? Error
)
{
    internal static AudioFileRecordingStatus FromNative(FfiAudioFileRecordingStatus value, string? error) =>
        new(
            value.Frames,
            value.MaxFrames,
            value.DroppedFrames,
            value.QueueDroppedFrames,
            (long)value.Discontinuities,
            value.Finished != 0,
            value.LimitReached != 0,
            error
        );
}
