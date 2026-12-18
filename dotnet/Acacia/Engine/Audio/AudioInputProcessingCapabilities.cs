namespace Acacia.Engine.Audio;

public readonly record struct AudioInputProcessingCapabilities(
    bool EchoCancellation,
    bool NoiseSuppression,
    bool AutomaticGainControl
);
