using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>Explicit opt-in for a binder whose state can be checkpointed without firing lifecycle effects.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public interface ITimelineCheckpointBinder
{
    ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context);
}
