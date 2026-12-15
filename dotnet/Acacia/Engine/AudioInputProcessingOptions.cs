namespace Acacia.Engine;

public readonly record struct AudioInputProcessingOptions(
    AudioInputProcessingMode EchoCancellation,
    AudioInputProcessingMode NoiseSuppression,
    AudioInputProcessingMode AutomaticGainControl
);
