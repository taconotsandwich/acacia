namespace Acacia.Engine.Audio;

public readonly record struct AudioInputProcessingStatus(
    AudioInputProcessingState EchoCancellation,
    AudioInputProcessingState NoiseSuppression,
    AudioInputProcessingState AutomaticGainControl
);
