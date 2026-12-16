using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Optional binder interface for tracks that consume binding slots beyond the primary entity.
/// </summary>
internal interface ITimelineContextTrackBinder : ITrackBinder
{
    void Evaluate(TimelineEvaluationContext context, TimelineClip clip, float localTime, float normalizedTime);

    void OnClipEnter(TimelineEvaluationContext context, TimelineClip clip) { }

    void OnClipExit(TimelineEvaluationContext context, TimelineClip clip) { }
}
