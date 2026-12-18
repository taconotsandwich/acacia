using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed record AudioEffectParameterInspection(
    AudioEffectParameterInfo Descriptor,
    AudioEffectParameterValue Value
);
