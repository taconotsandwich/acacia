namespace Acacia.Engine;

public readonly record struct AudioInputProcessingCapabilities(
    bool EchoCancellation,
    bool NoiseSuppression,
    bool AutomaticGainControl
);
