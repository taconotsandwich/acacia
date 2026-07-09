namespace Acacia.Engine.Timeline;

/// <summary>
/// AcaciaScript that drives a <see cref="TimelineAsset"/> on its owning entity. Holds all
/// per-entity playback state (current time, fired-marker set, fired-method-call set) and
/// invokes resolved <see cref="ITrackBinder"/>s through <see cref="TimelineSampler"/> each
/// frame. Sole runtime entry point for timeline evaluation.
/// </summary>
/// <remarks>
/// <para>
/// The per-frame logic is exposed as an internal <c>Tick(float deltaTime)</c> seam so unit
/// tests can drive playback with synthetic deltas without standing up the engine. The
/// engine's IUpdate hook is a thin shell over <c>Tick</c>.
/// </para>
/// <para>
/// Spec: the design notes sections 8.1, 8.2, 8.3, 8.5, 9.1.
/// </para>
/// </remarks>
public class TimelinePlayer : AcaciaScript, IUpdate, IStart, ILateUpdate, ITimelineTimeControl
{
    private readonly HashSet<int> _firedMarkers = new();
    private readonly HashSet<long> _firedMethodCallClips = new();
    private readonly Dictionary<MarkerTypeId, ITimelineMarkerHandler> _markerHandlers = new();

    private float _currentTime;
    private float _previousTime;
    private float _speed = 1f;
    private float _weight = 1f;
    private bool _includeLifecycleStartBoundary;
    /// <summary>Playback direction for PingPong mode. +1 forward, -1 backward.</summary>
    private int _direction = 1;

    // -----------------------------------------------------------------
    // Serialized fields
    // -----------------------------------------------------------------

    private TimelineAsset? _timeline;

    /// <summary>
    /// The timeline asset this player drives. Assign with <see cref="SetTimeline"/> so the
    /// required runtime binding set is supplied at the same time.
    /// </summary>
    public TimelineAsset? Timeline
    {
        get => _timeline;
        private set => _timeline = value;
    }

    /// <summary>Runtime values assigned to the timeline's authored binding slots.</summary>
    public TimelineBindingSet? Bindings { get; private set; }

    /// <summary>Assign the reusable timeline asset and the runtime binding values used to play it.</summary>
    public void SetTimeline(TimelineAsset asset, TimelineBindingSet bindings)
    {
        ArgumentNullException.ThrowIfNull(asset);
        ArgumentNullException.ThrowIfNull(bindings);

        Timeline = asset;
        Bindings = bindings;
        ResolveBinders(asset);
        ResolveMarkerHandlers(asset, _markerHandlers);
    }

    /// <summary>Validate the assigned asset and binding set. Returns errors when either is absent.</summary>
    public IReadOnlyList<TimelineValidationDiagnostic> Validate()
    {
        if (Timeline is null)
        {
            return new[]
            {
                new TimelineValidationDiagnostic(
                    TimelineDiagnosticSeverity.Error,
                    "TimelineMissing",
                    "timeline player has no timeline assigned"),
            };
        }

        return Bindings is null
            ? TimelineValidator.Validate(Timeline)
            : TimelineValidator.Validate(Timeline, Bindings);
    }

    /// <summary>Validate the assigned timeline and throw when any error is present.</summary>
    public void ValidateOrThrow()
    {
        var diagnostics = Validate();
        var error = diagnostics.FirstOrDefault(static d => d.Severity == TimelineDiagnosticSeverity.Error);
        if (error.Severity == TimelineDiagnosticSeverity.Error)
            throw new InvalidOperationException(error.Message);
    }

    private static void ResolveBinders(TimelineAsset asset)
    {
        foreach (var track in asset.Tracks)
        {
            if (track.Binder is not null) continue;
            if (TimelineRegistry.TryCreate(track.TypeId, out var binder) && binder is not null)
                track.Binder = binder;
        }
    }

    private static void ResolveMarkerHandlers(
        TimelineAsset asset,
        Dictionary<MarkerTypeId, ITimelineMarkerHandler> handlers)
    {
        handlers.Clear();
        foreach (var marker in asset.Markers)
        {
            if (handlers.ContainsKey(marker.TypeId)) continue;
            if (TimelineRegistry.TryCreateMarkerHandler(marker.TypeId, out var handler) && handler is not null)
                handlers[marker.TypeId] = handler;
        }
    }

    /// <summary>If true, calls <see cref="Play"/> automatically when the script first starts.</summary>
    public bool PlayOnStart { get; set; }

    /// <summary>How playback wraps at the end of the timeline.</summary>
    public WrapMode WrapMode { get; set; } = WrapMode.Once;

    /// <summary>Global speed multiplier applied to every <see cref="Update"/>'s delta time.</summary>
    public float Speed
    {
        get => _speed;
        set => _speed = value;
    }

    /// <summary>Time offset at which playback begins when <see cref="Play"/> is called.</summary>
    public float InitialTime { get; set; }

    /// <summary>
    /// Blend weight contributed by this player when multiple players drive the same property.
    /// Defaults to 1. Sampling consumers may use it to weight outputs.
    /// </summary>
    public float Weight
    {
        get => _weight;
        set => _weight = value;
    }

    // -----------------------------------------------------------------
    // Read-only playback state
    // -----------------------------------------------------------------

    /// <summary>Current playback lifecycle state.</summary>
    public PlaybackState State { get; private set; } = PlaybackState.Stopped;

    /// <summary>Current playback time, in seconds, relative to the timeline's start.</summary>
    public float CurrentTime => _currentTime;

    /// <summary>Total duration of the assigned timeline; 0 when <see cref="Timeline"/> is null.</summary>
    public float Duration => Timeline?.Duration ?? 0f;

    // -----------------------------------------------------------------
    // Events
    // -----------------------------------------------------------------

    /// <summary>
    /// Raised when a <see cref="TimelineMarker"/> is crossed during forward playback.
    /// Not re-fired on backward seek.
    /// </summary>
    public event Action<TimelineMarkerEvent>? Marker;

    /// <summary>Raised once when playback completes in <see cref="WrapMode.Once"/>.</summary>
    public event Action? OnFinished;

    // -----------------------------------------------------------------
    // Lifecycle
    // -----------------------------------------------------------------

    /// <summary>Implements <see cref="IStart"/>. Honors <see cref="PlayOnStart"/>.</summary>
    public void Start()
    {
        if (PlayOnStart) Play();
    }

    /// <summary>Implements <see cref="IUpdate"/>. Delegates to <see cref="Tick"/>.</summary>
    public void Update() => Tick(Time.DeltaTime);

    /// <summary>
    /// Implements <see cref="ILateUpdate"/>. Triggers the blend coordinator's flush so weighted
    /// blends from every player that updated this frame are applied exactly once. The first
    /// flush in a frame clears the queue; subsequent calls from other players are no-ops.
    /// </summary>
    public void LateUpdate() => TimelineBlendCoordinator.Flush();

    /// <summary>
    /// Advance playback by <paramref name="deltaTime"/> seconds. Exposed as an internal seam so
    /// tests can drive the player deterministically without an engine loop.
    /// </summary>
    internal void Tick(float deltaTime)
    {
        if (State != PlaybackState.Playing) return;

        // Spec 8.5: stop cleanly if the owning entity is gone. Only check when an entity is
        // actually assigned (bits != 0). The base AcaciaScript follows the same pattern for
        // its Enabled setter; without the guard, unit tests that exercise the playback math
        // without standing up the engine would hit an FFI entrypoint that does not exist.
        if (Entity.Inner.Bits != 0 && !IsAlive)
        {
            State = PlaybackState.Stopped;
            return;
        }

        if (Timeline is null) return;

        float effectiveDelta = deltaTime * _speed * _direction;
        float newTime;
        bool finished = false;

        switch (WrapMode)
        {
            case WrapMode.Once:
                newTime = AdvanceOnce(effectiveDelta, out finished);
                break;

            case WrapMode.Loop:
                newTime = AdvanceLoop(effectiveDelta);
                break;

            case WrapMode.PingPong:
                newTime = AdvancePingPong(effectiveDelta);
                break;

            default:
                throw new ArgumentOutOfRangeException(
                    nameof(WrapMode),
                    WrapMode,
                    "Unsupported timeline wrap mode.");
        }

        EvaluateValueTracks(newTime);

        _previousTime = _currentTime;
        _currentTime = newTime;
        _includeLifecycleStartBoundary = false;

        if (finished)
        {
            State = PlaybackState.Stopped;
            OnFinished?.Invoke();
        }
    }

    private void ProcessAllCrossings(float prev, float curr, bool includeLifecycleStartBoundary = false)
    {
        ProcessMarkerCrossings(prev, curr);
        ProcessMethodCallClipCrossings(prev, curr);
        ProcessClipLifecycleCrossings(prev, curr, includeLifecycleStartBoundary);
    }

    private float AdvanceOnce(float effectiveDelta, out bool finished)
    {
        float rawNewTime = _currentTime + effectiveDelta;
        float newTime = rawNewTime;
        finished = false;

        if (Timeline is not null && rawNewTime >= Timeline.Duration)
        {
            newTime = Timeline.Duration;
            finished = true;
        }
        else if (rawNewTime < 0f)
        {
            newTime = 0f;
        }

        // Crossings processed once on the clamped interval; the fired-set persists for the
        // rest of the Once session so markers never re-fire after Stop.
        ProcessAllCrossings(_currentTime, newTime, _includeLifecycleStartBoundary);
        return newTime;
    }

    private float AdvanceLoop(float effectiveDelta)
    {
        if (Timeline is null) return _currentTime;
        float duration = Timeline.Duration;
        if (duration <= 0f)
        {
            ProcessAllCrossings(_currentTime, _currentTime);
            return 0f;
        }

        float current = NormalizeLoopTime(_currentTime, duration);
        if (effectiveDelta >= 0f)
            return AdvanceLoopForward(current, effectiveDelta, duration, _includeLifecycleStartBoundary);
        return AdvanceLoopBackward(current, -effectiveDelta, duration);
    }

    private float AdvanceLoopForward(
        float current,
        float remaining,
        float duration,
        bool includeStartBoundary)
    {
        while (remaining > 0f)
        {
            float toEnd = duration - current;
            if (toEnd <= 0f)
            {
                ClearLoopFiredSets();
                current = 0f;
                continue;
            }

            if (remaining < toEnd)
            {
                float next = current + remaining;
                ProcessAllCrossings(current, next, includeStartBoundary);
                return next;
            }

            ProcessAllCrossings(current, duration, includeStartBoundary);
            remaining -= toEnd;
            ClearLoopFiredSets();
            current = 0f;
            includeStartBoundary = true;
        }
        return current;
    }

    private float AdvanceLoopBackward(float current, float remaining, float duration)
    {
        while (remaining > 0f)
        {
            if (current <= 0f)
            {
                ClearLoopFiredSets();
                current = duration;
                continue;
            }

            if (remaining <= current)
            {
                float next = current - remaining;
                ProcessAllCrossings(current, next);
                return next;
            }

            remaining -= current;
            ProcessAllCrossings(current, 0f);
            ClearLoopFiredSets();
            current = duration;
        }
        return current;
    }

    private float AdvancePingPong(float effectiveDelta)
    {
        if (Timeline is null) return _currentTime;
        float duration = Timeline.Duration;
        if (duration <= 0f)
        {
            _direction = 1;
            return 0f;
        }

        float current = Math.Clamp(_currentTime, 0f, duration);
        float remaining = MathF.Abs(effectiveDelta);
        int direction = effectiveDelta >= 0f ? 1 : -1;
        bool includeStartBoundary = _includeLifecycleStartBoundary;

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
                    ProcessAllCrossings(current, next, includeStartBoundary);
                    _direction = direction;
                    return next;
                }

                ProcessAllCrossings(current, duration, includeStartBoundary);
                remaining -= toEnd;
                current = duration;
                direction = -1;
                includeStartBoundary = false;
            }
            else
            {
                if (current <= 0f)
                {
                    direction = 1;
                    current = 0f;
                    includeStartBoundary = true;
                    continue;
                }

                if (remaining <= current)
                {
                    float next = current - remaining;
                    ProcessAllCrossings(current, next);
                    _direction = direction;
                    return next;
                }

                ProcessAllCrossings(current, 0f);
                remaining -= current;
                current = 0f;
                direction = 1;
                includeStartBoundary = true;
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
        if (State == PlaybackState.Stopped)
        {
            _currentTime = InitialTime;
            _previousTime = InitialTime;
            _direction = 1;
            _includeLifecycleStartBoundary = true;
            _firedMarkers.Clear();
            _firedMethodCallClips.Clear();
        }
        State = PlaybackState.Playing;
    }

    /// <summary>Pause without resetting <see cref="CurrentTime"/>.</summary>
    public void Pause()
    {
        if (State == PlaybackState.Playing) State = PlaybackState.Paused;
    }

    /// <summary>Stop playback and clear fired sets. Does not move the playback head.</summary>
    public void Stop()
    {
        State = PlaybackState.Stopped;
        _firedMarkers.Clear();
        _firedMethodCallClips.Clear();
    }

    /// <summary>
    /// Move the playback head to <paramref name="time"/>. Stateless sampling guarantees the
    /// next <see cref="Tick"/> produces output equivalent to having played to that time from
    /// the start. Markers between the previous and new time are NOT fired by Seek itself --
    /// they fire on subsequent forward crossings only (spec section 6).
    /// </summary>
    public void Seek(float time)
    {
        if (Timeline is not null)
        {
            if (time < 0f) time = 0f;
            else if (time > Timeline.Duration) time = Timeline.Duration;
        }
        _currentTime = time;
        _previousTime = time;
    }

    /// <summary>Set the playback head without firing skipped marker or clip-crossing events.</summary>
    public void SetTime(float time) => Seek(time);

    /// <summary>Convenience for <see cref="Speed"/>.</summary>
    public void SetSpeed(float speed) => _speed = speed;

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
    // Internal helpers (testable seams)
    // -----------------------------------------------------------------

    internal void ProcessMarkerCrossings(float prev, float curr)
    {
        if (Timeline is null) return;
        if (curr <= prev) return; // backward / no advance: no markers

        // Lower bound is inclusive so a marker at the same time as the previous tick fires on
        // the first forward step. The fired-set guards against re-fire on subsequent ticks.
        // Spec section 6: "Markers at t = 0 fire on the first frame of playback."
        var markers = Timeline.Markers;
        for (int i = 0; i < markers.Count; i++)
        {
            var marker = markers[i];
            if (marker.Time < prev || marker.Time > curr || !_firedMarkers.Add(i)) continue;
            var markerEvent = new TimelineMarkerEvent(
                marker.Id,
                marker.TypeId,
                marker.BindingId,
                marker.Payload);
            Marker?.Invoke(markerEvent);
            if (_markerHandlers.TryGetValue(marker.TypeId, out var handler))
                handler.OnMarker(markerEvent);
        }
    }

    internal void ProcessMethodCallClipCrossings(float prev, float curr)
    {
        if (Timeline is null) return;
        if (curr <= prev) return;

        for (int trackIndex = 0; trackIndex < Timeline.Tracks.Count; trackIndex++)
        {
            var track = Timeline.Tracks[trackIndex];
            if (track.Muted) continue;
            var clips = track.Clips;
            for (int clipIndex = 0; clipIndex < clips.Count; clipIndex++)
            {
                var clip = clips[clipIndex];
                if (clip.Duration > 0f) continue;
                // Same inclusive-lower / inclusive-upper rule as markers so clips at t=0
                // fire on the first forward tick. Fired-set guards against re-fire.
                if (clip.StartTime < prev || clip.StartTime > curr) continue;

                long key = ((long)trackIndex << 32) | (uint)clipIndex;
                if (_firedMethodCallClips.Contains(key)) continue;
                var binder = RequireBinder(track);
                if (binder is ITimelineContextTrackBinder contextBinder)
                {
                    contextBinder.OnClipEnter(CreateEvaluationContext(track, curr), clip);
                }
                else
                {
                    binder.OnClipEnter(ResolveRequiredTargetEntity(track), clip);
                }
                _firedMethodCallClips.Add(key);
            }
        }
    }

    internal void ProcessClipLifecycleCrossings(float prev, float curr) =>
        ProcessClipLifecycleCrossings(prev, curr, includeStartBoundary: false);

    private void ProcessClipLifecycleCrossings(float prev, float curr, bool includeStartBoundary)
    {
        if (Timeline is null) return;
        if (curr <= prev) return;

        foreach (var track in Timeline.Tracks)
        {
            if (track.Muted) continue;
            ITrackBinder? binder = null;
            ITimelineContextTrackBinder? contextBinder = null;
            TimelineEvaluationContext? context = null;
            EntityRef? targetEntity = null;
            foreach (var clip in track.Clips)
            {
                // Skip zero-duration clips here: their enter/exit collapses to a single
                // event handled by ProcessMethodCallClipCrossings.
                if (clip.Duration <= 0f) continue;

                bool entersAfterPrev = clip.StartTime > prev;
                bool entersAtIncludedBoundary = includeStartBoundary
                                                && AcaciaMath.Approximately(clip.StartTime, prev);
                if ((entersAfterPrev || entersAtIncludedBoundary) && clip.StartTime <= curr)
                {
                    binder ??= RequireBinder(track);
                    if (binder is ITimelineContextTrackBinder)
                    {
                        contextBinder ??= (ITimelineContextTrackBinder)binder;
                        context ??= CreateEvaluationContext(track, curr);
                        contextBinder.OnClipEnter(context.Value, clip);
                    }
                    else
                    {
                        targetEntity ??= ResolveRequiredTargetEntity(track);
                        binder.OnClipEnter(targetEntity.Value, clip);
                    }
                }

                if (clip.EndTime > prev && clip.EndTime <= curr)
                {
                    binder ??= RequireBinder(track);
                    if (binder is ITimelineContextTrackBinder)
                    {
                        contextBinder ??= (ITimelineContextTrackBinder)binder;
                        context ??= CreateEvaluationContext(track, curr);
                        contextBinder.OnClipExit(context.Value, clip);
                    }
                    else
                    {
                        targetEntity ??= ResolveRequiredTargetEntity(track);
                        binder.OnClipExit(targetEntity.Value, clip);
                    }
                }
            }
        }
    }

    private void EvaluateValueTracks(float timelineTime)
    {
        if (Timeline is null) return;

        for (int i = 0; i < Timeline.Tracks.Count; i++)
        {
            var track = Timeline.Tracks[i];
            if (track.Muted) continue;

            var active = TimelineSampler.FindActiveClips(track, timelineTime);
            if (active.Primary is null) continue;

            var binder = RequireBinder(track);
            if (binder is ITimelineContextTrackBinder contextBinder)
            {
                var context = CreateEvaluationContext(track, timelineTime);
                float primaryLocal = TimelineSampler.ClipLocalTime(active.Primary, timelineTime);
                float primaryNorm = TimelineSampler.ClipNormalizedTime(active.Primary, timelineTime);
                contextBinder.Evaluate(context, active.Primary, primaryLocal, primaryNorm);
                if (active.Secondary is not null)
                {
                    float secondaryLocal = TimelineSampler.ClipLocalTime(active.Secondary, timelineTime);
                    float secondaryNorm = TimelineSampler.ClipNormalizedTime(active.Secondary, timelineTime);
                    contextBinder.Evaluate(context, active.Secondary, secondaryLocal, secondaryNorm);
                }
                continue;
            }

            var targetEntity = ResolveRequiredTargetEntity(track);

            // For value-track clips, intercept the dispatch: sample here and post the result to
            // the blend coordinator. The coordinator computes the weighted blend across all
            // TimelinePlayers driving the same property and calls Apply once during LateUpdate.
            // The clip's own blend ramps are folded into the weight so per-clip blend-in/out
            // still works alongside per-player blending. When two clips on the same track
            // overlap (spec 5.2), both contribute to the per-(entity, type) pool so the
            // crossfade math is handled by the coordinator's normalization.
            bool posted = TryPostClipToBlendPool(targetEntity, track, active.Primary, timelineTime);
            if (active.Secondary is not null)
                posted |= TryPostClipToBlendPool(targetEntity, track, active.Secondary, timelineTime);
            if (posted) continue;

            // Tracks that don't participate in blending (activation, method call, audio, the
            // animation override) fall through to direct binder dispatch on the primary clip.
            float directPrimaryLocal = TimelineSampler.ClipLocalTime(active.Primary, timelineTime);
            float directPrimaryNorm = TimelineSampler.ClipNormalizedTime(active.Primary, timelineTime);
            binder.Evaluate(targetEntity, active.Primary, directPrimaryLocal, directPrimaryNorm);
        }
    }

    private static ITrackBinder RequireBinder(TimelineTrack track)
    {
        if (track.Binder is not null) return track.Binder;
        throw new InvalidOperationException(
            $"timeline track '{track.Name}' has no binder for TrackTypeId {track.TypeId.Value}");
    }

    private EntityRef ResolveRequiredTargetEntity(TimelineTrack track)
    {
        if (ResolveTargetEntity(track) is EntityRef entity) return entity;
        throw new InvalidOperationException(
            $"timeline track '{track.Id}' binding '{track.BindingId}' could not be resolved");
    }

    private EntityRef? ResolveTargetEntity(TimelineTrack track)
    {
        if (Bindings is null) return null;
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

    private bool TryPostClipToBlendPool(EntityRef targetEntity, TimelineTrack track, TimelineClip clip, float timelineTime)
    {
        float local = TimelineSampler.ClipLocalTime(clip, timelineTime);
        float weight = TimelineSampler.ClipBlendWeight(clip, timelineTime) * _weight;
        return TryPostBlended(targetEntity, track, clip, local, weight);
    }

    private bool TryPostBlended(EntityRef targetEntity, TimelineTrack track, TimelineClip clip, float localTime, float weight)
    {
        switch (clip)
        {
            case TimelineCurveClip<System.Numerics.Vector3> vec3Clip
                when track.Binder is ITrackBinder<System.Numerics.Vector3> vec3Binder:
                TimelineBlendCoordinator.PostVec3(
                    targetEntity, vec3Binder.PropertyPath, vec3Clip.Curve.Sample(localTime), weight, vec3Binder);
                return true;

            case TimelineCurveClip<System.Numerics.Quaternion> quatClip
                when track.Binder is ITrackBinder<System.Numerics.Quaternion> quatBinder:
                TimelineBlendCoordinator.PostQuaternion(
                    targetEntity, quatBinder.PropertyPath, quatClip.Curve.Sample(localTime), weight, quatBinder);
                return true;

            case TimelineCurveClip<float> floatClip
                when track.Binder is ITrackBinder<float> floatBinder:
                TimelineBlendCoordinator.PostFloat(
                    targetEntity, floatBinder.PropertyPath, floatClip.Curve.Sample(localTime), weight, floatBinder);
                return true;

            default:
                return false;
        }
    }
}
