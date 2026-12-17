using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class TimelineTrackCheckpoint
{
    /// <summary>For binders with no mutable lifecycle state or effects beyond coordinated property writes.</summary>
    public static ITimelineTrackCheckpoint Stateless { get; } = new Empty();

    private sealed class Empty : ITimelineTrackCheckpoint
    {
        public void Validate(TimelineEvaluationContext context) { }

        public void Restore(TimelineEvaluationContext context) { }
    }
}
