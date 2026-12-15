namespace Acacia.Engine.Timeline;

/// <summary>Binder for <see cref="TimelineCameraCutClip"/>.</summary>
public sealed class CameraCutTrackBinder : ITimelineContextTrackBinder
{
    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }

    public void Evaluate(
        TimelineEvaluationContext context,
        TimelineClip clip,
        float localTime,
        float normalizedTime)
    {
        if (clip is not TimelineCameraCutClip cut)
            throw new ArgumentException("CameraCutTrackBinder requires a TimelineCameraCutClip.", nameof(clip));
        if (!context.Bindings.TryGetCameraRig(cut.CameraBindingId, out _))
            throw new InvalidOperationException(
                $"Camera rig binding '{cut.CameraBindingId}' is not assigned.");
    }
}
