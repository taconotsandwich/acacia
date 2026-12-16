namespace Acacia.Engine;

public readonly record struct AudioInputProcessingStatus(
    AudioInputProcessingState EchoCancellation,
    AudioInputProcessingState NoiseSuppression,
    AudioInputProcessingState AutomaticGainControl
);
