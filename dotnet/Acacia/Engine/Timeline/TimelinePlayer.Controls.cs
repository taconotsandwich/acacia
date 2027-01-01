using Acacia.Engine.Animation;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Timeline;

public partial class TimelinePlayer
{
    private float AdvancePingPong(float effectiveDelta, ref CallbackFailures failures)
    {
        if (Timeline is null)
            return _currentTime;
        float duration = Timeline.Duration;
        if (duration <= 0f)
        {
            BeginTravel(0f, ref failures);
            _direction = 1;
            return 0f;
        }

        float current = Math.Clamp(_currentTime, 0f, duration);
        BeginTravel(current, ref failures);
        float remaining = MathF.Abs(effectiveDelta);
        int direction = effectiveDelta >= 0f ? 1 : -1;

        while (remaining > 0f)
        {
            if (direction > 0)
            {
                float toEnd = duration - current;
                if (toEnd <= 0f)
                {
                    direction = -1;
                    current = duration;
                    continue;
                }

                if (remaining <= toEnd)
                {
                    float next = current + remaining;
                    ProcessAllCrossings(current, next, ref failures);
                    _direction = direction;
                    return next;
                }

                ProcessAllCrossings(current, duration, ref failures);
                remaining -= toEnd;
                current = duration;
                direction = -1;
            }
            else
            {
                if (current <= 0f)
                {
                    direction = 1;
                    current = 0f;
                    continue;
                }

                if (remaining <= current)
                {
                    float next = current - remaining;
                    ProcessAllCrossings(current, next, ref failures);
                    _direction = direction;
                    return next;
                }

                ProcessAllCrossings(current, 0f, ref failures);
                remaining -= current;
                current = 0f;
                direction = 1;
            }
        }

        _direction = direction;
        return current;
    }

    private static float NormalizeLoopTime(float time, float duration)
    {
        float normalized = time - duration * MathF.Floor(time / duration);
        return normalized >= duration ? 0f : normalized;
    }

    private void ClearLoopFiredSets()
    {
        _firedMarkers.Clear();
        _firedMethodCallClips.Clear();
    }

    // -----------------------------------------------------------------
    // Playback control
    // -----------------------------------------------------------------

    /// <summary>Begin playing from <see cref="CurrentTime"/>, or from <see cref="InitialTime"/> if stopped.</summary>
    public void Play()
    {
        if (State == TimelinePlaybackState.Stopped)
        {
            _currentTime = InitialTime;
            _previousTime = InitialTime;
            _direction = 1;
            _reconcilePending = true;
            _firedMarkers.Clear();
            _firedMethodCallClips.Clear();
        }
        State = TimelinePlaybackState.Playing;
        Result = PlaybackResult.Active;
    }

    /// <summary>Pause without resetting <see cref="CurrentTime"/>.</summary>
    public void Pause()
    {
        if (State == TimelinePlaybackState.Playing)
            State = TimelinePlaybackState.Paused;
    }

    /// <summary>
    /// Stop playback, exit every entered clip, release every property the player drives and clear
    /// the fired sets. A property no other player drives gets back the value it had before the
    /// timeline drove it. Does not move the playback head.
    /// </summary>
    public void Stop()
    {
        var failures = new CallbackFailures();
        Stop(ref failures);
        failures.ThrowIfAny();
    }

    private void Stop(ref CallbackFailures failures)
    {
        State = TimelinePlaybackState.Stopped;
        if (Result == PlaybackResult.Active)
            Result = PlaybackResult.Cancelled;
        _firedMarkers.Clear();
        _firedMethodCallClips.Clear();
        ExitAllClips(ref failures);
        ReleaseAllProperties(ref failures);
    }

    /// <summary>
    /// Move the playback head to <paramref name="time"/>, clamped to the timeline. Seek fires
    /// nothing itself: the next <see cref="Tick"/> exits the clips the head left and enters the
    /// clips it is inside, with no events for the clips in between. Stateless sampling
    /// guarantees that Tick produces output equivalent to having played to that time from the
    /// start. Markers and method-call clips between the previous and new time never fire; they
    /// fire on subsequent forward crossings only.
    /// </summary>
    public void Seek(float time)
    {
        if (Timeline is not null)
        {
            if (time < 0f)
                time = 0f;
            else if (time > Timeline.Duration)
                time = Timeline.Duration;
        }
        _currentTime = time;
        _previousTime = time;
        _reconcilePending = true;
    }

    /// <summary>
    /// Set the playback head like <see cref="Seek"/>: skipped markers and clips fire nothing,
    /// and the next <see cref="Tick"/> exits the clips the head left and enters the clips it is
    /// inside.
    /// </summary>
    public void SetTime(float time) => Seek(time);

    /// <summary>Convenience for <see cref="Speed"/>.</summary>
    public void SetSpeed(float speed) => Speed = speed;

    // -----------------------------------------------------------------
    // Marker subscription helper
    // -----------------------------------------------------------------

    /// <summary>
    /// Subscribe to a marker id. Convenience over wiring <see cref="Marker"/> with a filter
    /// at the call site.
    /// </summary>
    public void Subscribe(TimelineMarkerId markerId, Action<TimelineMarkerEvent> callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        Marker += marker =>
        {
            if (marker.Id == markerId)
                callback(marker);
        };
    }

    // -----------------------------------------------------------------
    // Crossing and evaluation helpers
    // -----------------------------------------------------------------

    private void ProcessMarkerCrossings(float prev, float curr, ref CallbackFailures failures)
    {
        if (Timeline is null)
            return;
        if (curr <= prev)
            return; // backward / no advance: no markers

        // Lower bound is inclusive so a marker at the same time as the previous tick fires on
        // the first forward step. The fired-set guards against re-fire on subsequent ticks.
        // Markers at t = 0 fire on the first frame of playback.
        var markers = Timeline.Markers;
        for (int i = 0; i < markers.Count; i++)
        {
            var marker = markers[i];
            if (marker.Time < prev || marker.Time > curr || !_firedMarkers.Add(i))
                continue;
            if (SuppressReplayEvents)
                continue;
            var markerEvent = new TimelineMarkerEvent(marker.Id, marker.TypeId, marker.BindingId, marker.Payload);
            try
            {
                Marker?.Invoke(markerEvent);
            }
            catch (Exception exception)
            {
                failures.Add(exception);
            }
            if (!_markerHandlers.TryGetValue(marker.TypeId, out var handler))
                continue;
            try
            {
                handler.OnMarker(markerEvent);
            }
            catch (Exception exception)
            {
                failures.Add(exception);
            }
        }
    }

    private void ProcessMethodCallClipCrossings(float prev, float curr, ref CallbackFailures failures)
    {
        if (Timeline is null)
            return;
        if (curr <= prev)
            return;

        for (int trackIndex = 0; trackIndex < Timeline.Tracks.Count; trackIndex++)
        {
            var track = Timeline.Tracks[trackIndex];
            if (track.Muted)
                continue;
            var clips = track.Clips;
            for (int clipIndex = 0; clipIndex < clips.Count; clipIndex++)
            {
                var clip = clips[clipIndex];
                if (clip.Duration > 0f)
                    continue;
                // Same inclusive-lower / inclusive-upper rule as markers so clips at t=0
                // fire on the first forward tick. Fired-set guards against re-fire.
                if (clip.StartTime < prev || clip.StartTime > curr)
                    continue;

                long key = ClipKey(trackIndex, clipIndex);
                if (_firedMethodCallClips.Contains(key))
                    continue;
                if (SuppressReplayEvents)
                {
                    _firedMethodCallClips.Add(key);
                    continue;
                }
                try
                {
                    var binder = RequireBinder(trackIndex, track);
                    if (binder is ITimelineContextTrackBinder contextBinder)
                        contextBinder.OnClipEnter(CreateEvaluationContext(track, curr), clip);
                    else
                        binder.OnClipEnter(ResolveRequiredTargetEntity(track), clip);
                    // A call that throws stays unfired, so a later crossing of its time retries it.
                    _firedMethodCallClips.Add(key);
                }
                catch (Exception exception)
                {
                    failures.Add(exception);
                }
            }
        }
    }

    private void EvaluateValueTracks(float timelineTime, ref CallbackFailures failures)
    {
        if (Timeline is null)
            return;

        for (int i = 0; i < Timeline.Tracks.Count; i++)
        {
            var track = Timeline.Tracks[i];
            if (track.Muted)
                continue;
            try
            {
                EvaluateTrack(i, track, timelineTime);
            }
            catch (Exception exception)
            {
                failures.Add(exception);
            }
        }
    }

    private void EvaluateTrack(int trackIndex, TimelineTrack track, float timelineTime)
    {
        // A time no clip covers is filled by the clip extrapolating into that gap, if any;
        // the sampler maps its local and normalized time and gives it full weight there.
        var active = TimelineSampler.FindActiveClips(track, timelineTime);
        var primary = active.Primary ?? TimelineSampler.FindExtrapolatingClip(track, timelineTime);
        if (primary is null)
            return;

        var binder = RequireBinder(trackIndex, track);
        if (binder is ITimelineContextTrackBinder contextBinder)
        {
            var context = CreateEvaluationContext(track, timelineTime);
            float primaryLocal = TimelineSampler.ClipLocalTime(primary, timelineTime);
            float primaryNorm = TimelineSampler.ClipNormalizedTime(primary, timelineTime);
            contextBinder.Evaluate(context, primary, primaryLocal, primaryNorm);
            if (active.Secondary is not null)
            {
                float secondaryLocal = TimelineSampler.ClipLocalTime(active.Secondary, timelineTime);
                float secondaryNorm = TimelineSampler.ClipNormalizedTime(active.Secondary, timelineTime);
                contextBinder.Evaluate(context, active.Secondary, secondaryLocal, secondaryNorm);
            }
            return;
        }

        var targetEntity = ResolveRequiredTargetEntity(track);

        // For value-track clips, intercept the dispatch: sample here and post the result to
        // the blend coordinator. The coordinator computes the weighted blend across all
        // TimelinePlayers driving the same property and calls Apply once during LateUpdate.
        // The clip's own blend ramps are folded into the weight so per-clip blend-in/out
        // still works alongside per-player blending. When two clips on the same track
        // overlap, both contribute to the per-(entity, property path) pool so the
        // crossfade math is handled by the coordinator's normalization.
        bool posted = TryPostClipToBlendPool(targetEntity, binder, primary, timelineTime);
        if (active.Secondary is not null)
            posted |= TryPostClipToBlendPool(targetEntity, binder, active.Secondary, timelineTime);
        if (posted)
            return;

        // Tracks that don't participate in blending (activation, method call, audio, the
        // animation override) fall through to direct binder dispatch on the primary clip.
        float directPrimaryLocal = TimelineSampler.ClipLocalTime(primary, timelineTime);
        float directPrimaryNorm = TimelineSampler.ClipNormalizedTime(primary, timelineTime);
        binder.Evaluate(targetEntity, primary, directPrimaryLocal, directPrimaryNorm);
    }

    private ITrackBinder RequireBinder(int trackIndex, TimelineTrack track)
    {
        if (_binders[trackIndex] is { } binder)
            return binder;
        throw new InvalidOperationException(
            $"timeline track '{track.Name}' has no binder for TrackTypeId {track.TypeId.Value}"
        );
    }

    private Entity ResolveRequiredTargetEntity(TimelineTrack track)
    {
        if (ResolveTargetEntity(track) is Entity entity)
            return entity;
        throw new InvalidOperationException(
            $"timeline track '{track.Id}' binding '{track.BindingId}' could not be resolved"
        );
    }

    private Entity? ResolveTargetEntity(TimelineTrack track)
    {
        if (Bindings is null)
            return null;
        return Bindings.TryGetEntity(track.BindingId, out var entity) ? entity : null;
    }

    private TimelineEvaluationContext CreateEvaluationContext(TimelineTrack track, float timelineTime)
    {
        if (Timeline is null)
            throw new InvalidOperationException("timeline player has no timeline assigned");
        if (Bindings is null)
            throw new InvalidOperationException("timeline player has no binding set assigned");
        return new TimelineEvaluationContext(this, Timeline, Bindings, track, timelineTime);
    }

    private bool TryPostClipToBlendPool(Entity targetEntity, ITrackBinder binder, TimelineClip clip, float timelineTime)
    {
        // Handled by writing nothing: direct dispatch would sample the type's default.
        if (clip is ITimelineCurveClip { IsEmpty: true })
            return true;

        float local = TimelineSampler.ClipLocalTime(clip, timelineTime);
        float weight = TimelineSampler.ClipBlendWeight(clip, timelineTime) * _weight;
        return TryPostBlended(targetEntity, binder, clip, local, weight);
    }

    private bool TryPostBlended(
        Entity targetEntity,
        ITrackBinder binder,
        TimelineClip clip,
        float localTime,
        float weight
    )
    {
        switch (clip)
        {
            case TimelineCurveClip<System.Numerics.Vector3> vec3Clip
                when binder is ITrackBinder<System.Numerics.Vector3> vec3Binder:
                if (ClaimProperty(targetEntity, vec3Binder, weight))
                    TimelineBlendCoordinator.PostVec3(
                        targetEntity,
                        vec3Binder.PropertyPath,
                        vec3Clip.Curve.Sample(localTime),
                        weight,
                        vec3Binder
                    );
                return true;

            case TimelineCurveClip<System.Numerics.Quaternion> quatClip
                when binder is ITrackBinder<System.Numerics.Quaternion> quatBinder:
                if (ClaimProperty(targetEntity, quatBinder, weight))
                    TimelineBlendCoordinator.PostQuaternion(
                        targetEntity,
                        quatBinder.PropertyPath,
                        quatClip.Curve.Sample(localTime),
                        weight,
                        quatBinder
                    );
                return true;

            case TimelineCurveClip<float> floatClip when binder is ITrackBinder<float> floatBinder:
                if (ClaimProperty(targetEntity, floatBinder, weight))
                    TimelineBlendCoordinator.PostFloat(
                        targetEntity,
                        floatBinder.PropertyPath,
                        floatClip.Curve.Sample(localTime),
                        weight,
                        floatBinder
                    );
                return true;

            case TimelineCurveClip<System.Numerics.Vector2> vec2Clip
                when binder is ITrackBinder<System.Numerics.Vector2> vec2Binder:
                if (ClaimProperty(targetEntity, vec2Binder, weight))
                    TimelineBlendCoordinator.PostVec2(
                        targetEntity,
                        vec2Binder.PropertyPath,
                        vec2Clip.Curve.Sample(localTime),
                        weight,
                        vec2Binder
                    );
                return true;

            case TimelineCurveClip<System.Numerics.Vector4> vec4Clip
                when binder is ITrackBinder<System.Numerics.Vector4> vec4Binder:
                if (ClaimProperty(targetEntity, vec4Binder, weight))
                    TimelineBlendCoordinator.PostVec4(
                        targetEntity,
                        vec4Binder.PropertyPath,
                        vec4Clip.Curve.Sample(localTime),
                        weight,
                        vec4Binder
                    );
                return true;

            case TimelineCurveClip<Color> colorClip when binder is ITrackBinder<Color> colorBinder:
                if (ClaimProperty(targetEntity, colorBinder, weight))
                    TimelineBlendCoordinator.PostColor(
                        targetEntity,
                        colorBinder.PropertyPath,
                        colorClip.Curve.Sample(localTime),
                        weight,
                        colorBinder
                    );
                return true;

            default:
                // Discrete values (bool, int, enums, asset references) post a selection instead.
                return clip is ITimelineCurveClip curveClip
                    && curveClip.TryPostDiscrete(this, targetEntity, binder, localTime, weight);
        }
    }
}
