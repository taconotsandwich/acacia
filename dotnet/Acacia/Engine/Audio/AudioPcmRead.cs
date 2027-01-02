namespace Acacia.Engine.Audio;

/// <summary>Metadata for the first returned frame. Gaps are reported once, on the first read after the gap.</summary>
public readonly record struct AudioPcmRead(
    int Frames,
    ulong SourceFrame,
    ulong HostTimeNanos,
    ulong DspSample,
    int DspSampleRate,
    ulong DroppedFrames,
    bool Discontinuous,
    AudioTimestampSource TimestampSource
)
{
    internal static AudioPcmRead FromNative(FfiAudioPcmRead read) =>
        new(
            checked((int)read.Frames),
            read.SourceFrame,
            read.HostTimeNanos,
            read.DspSample,
            (int)read.DspSampleRate,
            read.DroppedFrames,
            read.Discontinuous != 0,
            (AudioTimestampSource)read.TimestampSource
        );
}
