using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

/// <summary>Binder for <see cref="TimelineNestedTimelineClip"/>.</summary>
internal sealed class NestedTimelineTrackBinder : ITimelineContextTrackBinder, ITimelineCheckpointBinder
{
    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context) =>
        TimelineTrackCheckpoint.Stateless;

    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }

    public void Evaluate(TimelineEvaluationContext context, TimelineClip clip, float localTime, float normalizedTime)
    {
        if (clip is not TimelineNestedTimelineClip nested)
            throw new ArgumentException(
                "NestedTimelineTrackBinder requires a TimelineNestedTimelineClip.",
                nameof(clip)
            );
        RequireTimeControl(context.Bindings, nested.TimelineBindingId).SetTime(localTime);
    }

    public void OnClipEnter(TimelineEvaluationContext context, TimelineClip clip)
    {
        if (clip is not TimelineNestedTimelineClip nested)
            throw new ArgumentException(
                "NestedTimelineTrackBinder requires a TimelineNestedTimelineClip.",
                nameof(clip)
            );
        RequireTimeControl(context.Bindings, nested.TimelineBindingId).Play();
    }

    public void OnClipExit(TimelineEvaluationContext context, TimelineClip clip)
    {
        if (clip is not TimelineNestedTimelineClip nested)
            throw new ArgumentException(
                "NestedTimelineTrackBinder requires a TimelineNestedTimelineClip.",
                nameof(clip)
            );
        RequireTimeControl(context.Bindings, nested.TimelineBindingId).Stop();
    }

    private static ITimelineTimeControl RequireTimeControl(TimelineBindingSet bindings, TimelineBindingId bindingId)
    {
        if (bindings.TryGetTimeControl(bindingId, out var timeControl))
            return timeControl;
        throw new InvalidOperationException($"Nested timeline binding '{bindingId}' is not assigned.");
    }
}
