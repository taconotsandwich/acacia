namespace Acacia.Engine.Timeline;

/// <summary>Evaluation context supplied to binders that need access to runtime bindings.</summary>
public readonly record struct TimelineEvaluationContext(
    TimelinePlayer Player,
    TimelineDefinition Asset,
    TimelineBindingSet Bindings,
    TimelineTrack Track,
    float TimelineTime
);
