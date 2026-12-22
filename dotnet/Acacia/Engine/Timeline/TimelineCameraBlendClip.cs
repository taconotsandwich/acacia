using Acacia.Engine.Curves;

namespace Acacia.Engine.Timeline;

/// <summary>Camera blend clip between two camera-rig bindings.</summary>
public sealed class TimelineCameraBlendClip : TimelineClip
{
    internal TimelineCameraBlendClip(
        TimelineClipId id,
        float startTime,
        float duration,
        TimelineBindingId fromCameraBindingId,
        TimelineBindingId toCameraBindingId,
        Ease blendCurve = default
    )
        : base(id, startTime, duration)
    {
        FromCameraBindingId = fromCameraBindingId;
        ToCameraBindingId = toCameraBindingId;
        BlendCurve = blendCurve;
    }

    /// <summary>Camera rig binding used as the blend source.</summary>
    public TimelineBindingId FromCameraBindingId { get; }

    /// <summary>Camera rig binding used as the blend destination.</summary>
    public TimelineBindingId ToCameraBindingId { get; }

    /// <summary>Curve applied to normalized blend progress.</summary>
    public Ease BlendCurve { get; }
}
