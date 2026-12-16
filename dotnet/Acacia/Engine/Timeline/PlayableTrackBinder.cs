using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

/// <summary>Binder for <see cref="TimelinePlayableClip"/>.</summary>
internal sealed class PlayableTrackBinder : ITimelineContextTrackBinder, ITimelineCheckpointBinder
{
    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context) =>
        TimelineTrackCheckpoint.Stateless;

    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }

    public void Evaluate(TimelineEvaluationContext context, TimelineClip clip, float localTime, float normalizedTime)
    {
        if (clip is not TimelinePlayableClip playable)
            throw new ArgumentException("PlayableTrackBinder requires a TimelinePlayableClip.", nameof(clip));
        if (
            !context.Bindings.HasAsset(playable.PlayableBindingId)
            && !context.Bindings.HasTimeline(playable.PlayableBindingId)
            && !context.Bindings.HasTimeControl(playable.PlayableBindingId)
            && !context.Bindings.TryGetEntity(playable.PlayableBindingId, out _)
        )
        {
            throw new InvalidOperationException($"Playable binding '{playable.PlayableBindingId}' is not assigned.");
        }
        if (context.Bindings.TryGetTimeControl(playable.PlayableBindingId, out var timeControl))
            timeControl.SetTime(localTime);
    }

    public void OnClipEnter(TimelineEvaluationContext context, TimelineClip clip)
    {
        if (clip is not TimelinePlayableClip playable)
            throw new ArgumentException("PlayableTrackBinder requires a TimelinePlayableClip.", nameof(clip));
        if (context.Bindings.TryGetTimeControl(playable.PlayableBindingId, out var timeControl))
            timeControl.Play();
    }

    public void OnClipExit(TimelineEvaluationContext context, TimelineClip clip)
    {
        if (clip is not TimelinePlayableClip playable)
            throw new ArgumentException("PlayableTrackBinder requires a TimelinePlayableClip.", nameof(clip));
        if (context.Bindings.TryGetTimeControl(playable.PlayableBindingId, out var timeControl))
            timeControl.Stop();
    }
}
