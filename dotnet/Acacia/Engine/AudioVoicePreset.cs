namespace Acacia.Engine;

public readonly record struct AudioEffectParameter(int Index, float Value);

public readonly record struct AudioEffectPreset(AudioEffectType Type)
{
    public IReadOnlyList<AudioEffectParameter>? Parameters { get; init; }
    public bool Bypass { get; init; }
    public string? ImpulseResponse { get; init; }
}

public readonly record struct AudioVoiceSend(AudioBusId Bus, float Level, bool PreFader = false);

public sealed class AudioVoicePreset
{
    public IReadOnlyList<AudioEffectPreset> Effects { get; init; } = Array.Empty<AudioEffectPreset>();
    public IReadOnlyList<AudioVoiceSend> Sends { get; init; } = Array.Empty<AudioVoiceSend>();
    /// <summary>Initial gain modulators in slot order; null preserves an empty slot. Applying a preset restarts them and clears unused slots.</summary>
    public IReadOnlyList<AudioVolumeModulator?> VolumeModulators { get; init; } = Array.Empty<AudioVolumeModulator?>();
}
