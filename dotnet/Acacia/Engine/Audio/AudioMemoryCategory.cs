namespace Acacia.Engine.Audio;

/// <summary>A share of the audio memory budget.</summary>
public enum AudioMemoryCategory : byte
{
    Samples,
    Streams,
    Analysis,
    Recording,
    Dsp,
}
