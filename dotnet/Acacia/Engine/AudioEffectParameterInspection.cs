namespace Acacia.Engine;

public sealed record AudioEffectParameterInspection(
    AudioEffectParameterInfo Descriptor,
    AudioEffectParameterValue Value
);
