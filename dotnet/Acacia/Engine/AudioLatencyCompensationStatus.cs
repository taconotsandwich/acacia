namespace Acacia.Engine;

public readonly record struct AudioLatencyCompensationStatus(
    AudioLatencyCompensationState State,
    uint BudgetFrames,
    uint RequiredFrames
);
