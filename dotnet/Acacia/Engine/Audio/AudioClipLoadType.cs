namespace Acacia.Engine.Audio;

/// <summary>How an audio clip is represented by the runtime asset system.</summary>
public enum AudioClipLoadType : byte
{
    Buffer = 0,
    Streaming = 1,
}
