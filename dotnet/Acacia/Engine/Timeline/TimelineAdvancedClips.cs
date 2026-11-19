using Acacia.Engine.Tweening;

namespace Acacia.Engine.Timeline;

/// <summary>Mode for a general control clip.</summary>
public enum TimelineControlMode : byte
{
    EnableEntity = 0,
    SpawnPrefab = 1,
    DriveNestedTimeline = 2,
    DriveTimeControl = 3,
}

/// <summary>
/// General control clip. The controlled object is addressed by an explicit binding slot id.
/// </summary>
public sealed class TimelineControlClip : TimelineClip
{
    public TimelineControlClip(
        TimelineClipId id,
        float startTime,
        float duration,
        TimelineBindingId controlledBindingId,
        TimelineControlMode mode)
        : base(id, startTime, duration)
    {
        ControlledBindingId = controlledBindingId;
        Mode = mode;
    }

    /// <summary>Binding slot controlled by this clip.</summary>
    public TimelineBindingId ControlledBindingId { get; }

    /// <summary>Control operation to perform while the clip is active.</summary>
    public TimelineControlMode Mode { get; }
}

/// <summary>Clip that drives a nested timeline through a time-control binding.</summary>
public sealed class TimelineNestedTimelineClip : TimelineClip
{
    public TimelineNestedTimelineClip(
        TimelineClipId id,
        float startTime,
        float duration,
        TimelineBindingId timelineBindingId)
        : base(id, startTime, duration)
    {
        TimelineBindingId = timelineBindingId;
    }

    /// <summary>Binding slot containing the nested timeline controller.</summary>
    public TimelineBindingId TimelineBindingId { get; }
}

/// <summary>Instant or ranged camera cut clip.</summary>
public sealed class TimelineCameraCutClip : TimelineClip
{
    public TimelineCameraCutClip(
        TimelineClipId id,
        float startTime,
        float duration,
        TimelineBindingId cameraBindingId)
        : base(id, startTime, duration)
    {
        CameraBindingId = cameraBindingId;
    }

    /// <summary>Camera rig binding selected by this clip.</summary>
    public TimelineBindingId CameraBindingId { get; }
}

/// <summary>Camera blend clip between two camera-rig bindings.</summary>
public sealed class TimelineCameraBlendClip : TimelineClip
{
    public TimelineCameraBlendClip(
        TimelineClipId id,
        float startTime,
        float duration,
        TimelineBindingId fromCameraBindingId,
        TimelineBindingId toCameraBindingId,
        Ease blendCurve = Ease.Linear)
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

/// <summary>General playable clip. The playable object is resolved by binding id.</summary>
public sealed class TimelinePlayableClip : TimelineClip
{
    public TimelinePlayableClip(
        TimelineClipId id,
        float startTime,
        float duration,
        TimelineBindingId playableBindingId)
        : base(id, startTime, duration)
    {
        PlayableBindingId = playableBindingId;
    }

    /// <summary>Binding slot containing the playable target.</summary>
    public TimelineBindingId PlayableBindingId { get; }
}

/// <summary>Minimal time-control contract for timeline-driven objects.</summary>
public interface ITimelineTimeControl
{
    void SetTime(float time);
    void Play();
    void Pause();
    void Stop();
}

/// <summary>Evaluation context supplied to binders that need access to runtime bindings.</summary>
public readonly record struct TimelineEvaluationContext(
    TimelinePlayer Player,
    TimelineDefinition Asset,
    TimelineBindingSet Bindings,
    TimelineTrack Track,
    float TimelineTime);

/// <summary>
/// Optional binder interface for tracks that consume binding slots beyond the primary entity.
/// </summary>
public interface ITimelineContextTrackBinder : ITrackBinder
{
    void Evaluate(TimelineEvaluationContext context, TimelineClip clip, float localTime, float normalizedTime);

    void OnClipEnter(TimelineEvaluationContext context, TimelineClip clip) { }

    void OnClipExit(TimelineEvaluationContext context, TimelineClip clip) { }
}
