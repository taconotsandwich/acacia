namespace Acacia.Engine.Audio;

public readonly record struct AudioInputProcessingOptions(
    AudioInputProcessingMode EchoCancellation,
    AudioInputProcessingMode NoiseSuppression,
    AudioInputProcessingMode AutomaticGainControl
);
