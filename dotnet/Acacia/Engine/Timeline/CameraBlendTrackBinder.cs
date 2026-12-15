namespace Acacia.Engine.Timeline;

/// <summary>Binder for <see cref="TimelineCameraBlendClip"/>.</summary>
public sealed class CameraBlendTrackBinder : ITimelineContextTrackBinder
{
    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }

    public void Evaluate(
        TimelineEvaluationContext context,
        TimelineClip clip,
        float localTime,
        float normalizedTime)
    {
        if (clip is not TimelineCameraBlendClip blend)
            throw new ArgumentException(
                "CameraBlendTrackBinder requires a TimelineCameraBlendClip.",
                nameof(clip));
        if (!context.Bindings.TryGetCameraRig(blend.FromCameraBindingId, out _))
            throw new InvalidOperationException(
                $"Camera rig binding '{blend.FromCameraBindingId}' is not assigned.");
        if (!context.Bindings.TryGetCameraRig(blend.ToCameraBindingId, out _))
            throw new InvalidOperationException(
                $"Camera rig binding '{blend.ToCameraBindingId}' is not assigned.");
    }
}
