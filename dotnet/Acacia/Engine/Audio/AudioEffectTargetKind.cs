namespace Acacia.Engine.Audio;

/// <summary>What an effect is installed on.</summary>
public abstract record AudioEffectTargetKind
{
    private AudioEffectTargetKind() { }

    /// <summary>A mixer bus.</summary>
    public sealed record Bus(AudioBusId Id) : AudioEffectTargetKind;

    /// <summary>One playing voice.</summary>
    public sealed record Voice(AudioVoiceId Id) : AudioEffectTargetKind;
}
