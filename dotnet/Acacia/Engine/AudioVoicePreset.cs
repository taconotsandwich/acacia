namespace Acacia.Engine;

public readonly record struct AudioEffectParameter(int Index, AudioEffectValue Value);

public readonly record struct AudioEffectPreset(AudioEffectType Type)
{
    public AudioEffectPreset(string processor) : this(AudioEffectType.Custom)
    {
        Processor = processor;
    }

    public string? Processor { get; init; }
    public IReadOnlyList<AudioEffectParameter>? Parameters { get; init; }
    public bool Bypass { get; init; }
    public AudioBusId? Sidechain { get; init; }
    public string? ImpulseResponse { get; init; }

    internal void Validate()
    {
        EnumGuards.ThrowIfUndefined(Type, nameof(Type));
        if (Type == AudioEffectType.Custom)
        {
            if (string.IsNullOrWhiteSpace(Processor) || Processor.Contains('\0') || System.Text.Encoding.UTF8.GetByteCount(Processor) > 256)
                throw new ArgumentException("Custom presets require a processor name of 1..256 UTF-8 bytes without NUL.", nameof(Processor));
        }
        else if (!string.IsNullOrEmpty(Processor))
            throw new ArgumentException("Only custom presets accept a processor name.", nameof(Processor));
        if (ImpulseResponse is { Length: > 0 } impulse &&
            (Type != AudioEffectType.ConvolutionReverb || System.Text.Encoding.UTF8.GetByteCount(impulse) > 4096))
            throw new ArgumentException("Only convolution presets accept an impulse key, up to 4096 UTF-8 bytes.", nameof(ImpulseResponse));
        if (Sidechain.HasValue && Type != AudioEffectType.MultibandDynamics)
            throw new ArgumentException("External detectors require multiband dynamics.", nameof(Sidechain));
        if (Parameters is null)
            return;
        if (Parameters.Count > 64)
            throw new ArgumentException("A preset effect supports at most 64 parameter edits.", nameof(Parameters));
        foreach (var parameter in Parameters)
        {
            ArgumentOutOfRangeException.ThrowIfNegative(parameter.Index);
            ArgumentOutOfRangeException.ThrowIfGreaterThanOrEqual(parameter.Index, 64);
            ArgumentNullException.ThrowIfNull(parameter.Value);
            switch (parameter.Value)
            {
                case AudioEffectValue.Float value:
                    RuntimeReferenceGuards.RequireFinite(value.Value, nameof(Parameters));
                    break;
                case AudioEffectValue.Integer or AudioEffectValue.Boolean:
                    break;
                case AudioEffectValue.Data value:
                    ArgumentOutOfRangeException.ThrowIfGreaterThan(value.Value.Length, 65_536);
                    break;
                default:
                    throw new ArgumentException("Unknown audio effect value type.", nameof(Parameters));
            }
            if (Type != AudioEffectType.Custom && parameter.Value is not AudioEffectValue.Float)
                throw new ArgumentException("Built-in effects require float parameters.", nameof(Parameters));
        }
    }
}

public readonly record struct AudioVoiceSend(AudioBusId Bus, float Level, bool PreFader = false);

public sealed class AudioPreset
{
    public IReadOnlyList<AudioEffectPreset> Effects { get; init; } = Array.Empty<AudioEffectPreset>();
    public IReadOnlyList<AudioVoiceSend> Sends { get; init; } = Array.Empty<AudioVoiceSend>();
    /// <summary>Initial modulators in slot order; null preserves an empty slot. Applying a preset restarts them and clears unused slots.</summary>
    public IReadOnlyList<AudioModulator?> Modulators { get; init; } = Array.Empty<AudioModulator?>();
}
