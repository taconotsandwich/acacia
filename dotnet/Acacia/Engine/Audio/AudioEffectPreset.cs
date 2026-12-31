namespace Acacia.Engine.Audio;

internal readonly record struct AudioEffectPreset(AudioEffectKind Kind)
{
    public AudioEffectPreset(string processor)
        : this(AudioEffectKind.Custom)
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
        EnumGuards.ThrowIfUndefined(Kind, nameof(Kind));
        if (Kind != AudioEffectKind.Custom && !string.IsNullOrEmpty(Processor))
            throw new ArgumentException("Only custom presets accept a processor name.", nameof(Processor));
        if (
            ImpulseResponse is { Length: > 0 } impulse
            && (Kind != AudioEffectKind.ConvolutionReverb || System.Text.Encoding.UTF8.GetByteCount(impulse) > 4096)
        )
            throw new ArgumentException(
                "Only convolution presets accept an impulse key, up to 4096 UTF-8 bytes.",
                nameof(ImpulseResponse)
            );
        if (Sidechain.HasValue && Kind != AudioEffectKind.MultibandDynamics)
            throw new ArgumentException("External detectors require multiband dynamics.", nameof(Sidechain));
        IReadOnlyList<AudioEffectParameter> parameters = Parameters ?? [];
        Require(parameters.Count <= 64, "at most 64 parameter edits are supported");
        foreach (var parameter in parameters)
        {
            ArgumentOutOfRangeException.ThrowIfNegative(parameter.Index);
            Require(parameter.Index < 64, "parameter index must be below 64");
            ArgumentNullException.ThrowIfNull(parameter.Value);
            switch (parameter.Value)
            {
                case AudioEffectParameterValue.Float value:
                    Require(float.IsFinite(value.Value), "float parameters must be finite");
                    break;
                case AudioEffectParameterValue.Integer or AudioEffectParameterValue.Boolean:
                    break;
                case AudioEffectParameterValue.Data value:
                    Require(value.Value.Length <= 65_536, "parameter data exceeds the supported byte limit");
                    break;
                default:
                    throw new ArgumentException("Unknown audio effect parameter value type.", nameof(Parameters));
            }
        }
        if (Kind == AudioEffectKind.Custom)
            AudioGuards.RequireParameter(
                !string.IsNullOrWhiteSpace(Processor)
                    && !Processor.Contains('\0')
                    && System.Text.Encoding.UTF8.GetByteCount(Processor) <= 256,
                "native audio processor",
                "processor name must contain 1..256 bytes without NUL"
            );
        else
            foreach (var parameter in parameters)
                AudioGuards.RequireParameter(
                    parameter.Value is AudioEffectParameterValue.Float,
                    "effect parameter",
                    "parameter type mismatch, non-finite value, or oversized data"
                );
    }

    private static void Require(bool valid, string reason) =>
        AudioGuards.RequireParameter(valid, "effect preset", reason);
}
