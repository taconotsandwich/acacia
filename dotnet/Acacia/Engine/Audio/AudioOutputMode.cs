namespace Acacia.Engine.Audio;

/// <summary>Whether the physical output or application advances the mixer.</summary>
public enum AudioOutputMode : byte
{
    Realtime = 0,
    Manual = 1,
}
