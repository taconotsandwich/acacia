namespace Acacia.Engine;

internal readonly record struct AudioLatencyCompensationStatus(
    AudioLatencyCompensationState State,
    uint BudgetFrames,
    uint RequiredFrames
);
