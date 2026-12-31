namespace Acacia.Engine.Audio;

/// <summary>Which value an <see cref="AudioModulationTarget"/> moves.</summary>
public enum AudioModulationTargetKind : byte
{
    Volume = 0,
    PlaybackRate = 1,
    EffectParameter = 3,
    SendLevel = 2,
    Pan = 4,
    Transposition = 5,
}
