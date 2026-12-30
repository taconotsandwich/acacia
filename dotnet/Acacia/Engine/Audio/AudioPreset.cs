namespace Acacia.Engine.Audio;

internal sealed class AudioPreset
{
    public IReadOnlyList<AudioEffectPreset> Effects { get; init; } = Array.Empty<AudioEffectPreset>();
    public IReadOnlyList<AudioVoiceSend> Sends { get; init; } = Array.Empty<AudioVoiceSend>();

    /// <summary>
    /// Initial modulators in slot order; null preserves an empty slot. Applying a preset restarts them and clears
    /// unused slots.
    /// </summary>
    public IReadOnlyList<AudioModulator?> Modulators { get; init; } = Array.Empty<AudioModulator?>();
}
