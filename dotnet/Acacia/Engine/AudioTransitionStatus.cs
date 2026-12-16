namespace Acacia.Engine;

public readonly record struct AudioTransitionStatus(
    AudioTransitionPhase Phase,
    AudioTransitionLatePolicy LatePolicy,
    double DestinationSeconds,
    ulong? StartSample,
    bool CancellationRequested
);
