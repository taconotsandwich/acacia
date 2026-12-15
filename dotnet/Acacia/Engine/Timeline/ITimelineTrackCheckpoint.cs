namespace Acacia.Engine.Timeline;

/// <summary>
/// Opaque in-process binder state. Validate must not mutate; Restore must not fire
/// gameplay callbacks and must not throw after validation. Never serialize live handles.
/// </summary>
public interface ITimelineTrackCheckpoint
{
    void Validate(TimelineEvaluationContext context);
    void Restore(TimelineEvaluationContext context);
}
