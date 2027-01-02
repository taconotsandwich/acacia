namespace Acacia.Engine.Audio;

public readonly record struct AudioClipAnalysisProgress(
    ulong ProcessedFrames,
    ulong? TotalFrames,
    int SampleRate,
    int Channels,
    AudioClipAnalysisState State,
    float Peak,
    float Rms,
    ulong StartFrame
)
{
    internal static AudioClipAnalysisProgress FromNative(FfiAudioClipAnalysisProgress value) =>
        new(
            value.ProcessedFrames,
            value.TotalKnown != 0 ? value.TotalFrames : null,
            (int)value.SampleRate,
            value.Channels,
            (AudioClipAnalysisState)value.State,
            value.Peak,
            value.Rms,
            value.StartFrame
        );
}
