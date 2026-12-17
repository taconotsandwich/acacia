using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>Explicit opt-in for a binder whose state can be checkpointed without firing lifecycle effects.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public interface ITimelineCheckpointBinder
{
    ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context);
}
