using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Opaque in-process binder state. Validate must not mutate; Restore must not fire
/// gameplay callbacks and must not throw after validation. Never serialize live handles.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public interface ITimelineTrackCheckpoint
{
    void Validate(TimelineEvaluationContext context);
    void Restore(TimelineEvaluationContext context);
}
