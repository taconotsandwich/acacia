namespace Acacia.Engine.Audio;

/// <summary>The sample format of a captured file.</summary>
public enum AudioCaptureFormat : byte
{
    /// <summary>16-bit PCM, which every player reads; the mix clips at full scale.</summary>
    Int16 = 0,

    /// <summary>32-bit float, the mix as rendered.</summary>
    Float32 = 1,
}
