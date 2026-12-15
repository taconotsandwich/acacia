namespace Acacia.Engine.Timeline;

/// <summary>Explicit opt-in for a binder whose state can be checkpointed without firing lifecycle effects.</summary>
public interface ITimelineCheckpointBinder
{
    ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context);
}
