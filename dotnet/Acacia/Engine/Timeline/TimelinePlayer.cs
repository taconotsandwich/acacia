namespace Acacia.Engine.Timeline;

/// <summary>
/// AcaciaScript that drives a <see cref="TimelineAsset"/> on its owning entity. Holds all
/// per-entity playback state (current time, fired-signal set, fired-method-call set) and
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
public class TimelinePlayer : AcaciaScript, IUpdate, IStart, ILateUpdate
{
    private readonly HashSet<int> _firedSignals = new();
    private readonly HashSet<long> _firedMethodCallClips = new();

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
    /// The timeline asset this player drives. Setting this property triggers binder resolution:
    /// for every track whose binder is still null and whose <see cref="TrackTypeId"/> is registered
    /// in <see cref="TimelineRegistry"/>, a fresh binder instance is constructed and attached.
    /// </summary>
    public TimelineAsset? Timeline
    {
        get => _timeline;
        set
        {
            _timeline = value;
            if (value is not null) ResolveBinders(value);
        }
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
    /// Raised when a <see cref="TimelineSignal"/> is crossed during forward playback. Args:
    /// <c>(signalName, payload)</c>. Not re-fired on backward seek.
    /// </summary>
    public event Action<string, string>? OnSignal;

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
        ProcessSignalCrossings(prev, curr);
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
        // rest of the Once session so signals never re-fire after Stop.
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
        _firedSignals.Clear();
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
            _firedSignals.Clear();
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
        _firedSignals.Clear();
        _firedMethodCallClips.Clear();
    }

    /// <summary>
    /// Move the playback head to <paramref name="time"/>. Stateless sampling guarantees the
    /// next <see cref="Tick"/> produces output equivalent to having played to that time from
    /// the start. Signals between the previous and new time are NOT fired by Seek itself --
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

    /// <summary>Convenience for <see cref="Speed"/>.</summary>
    public void SetSpeed(float speed) => _speed = speed;

    // -----------------------------------------------------------------
    // Signal subscription helper
    // -----------------------------------------------------------------

    /// <summary>
    /// Subscribe to a named signal. Convenience over wiring <see cref="OnSignal"/> with a
    /// name filter at the call site.
    /// </summary>
    public void Subscribe(string signalName, Action<string> callback)
    {
        ArgumentException.ThrowIfNullOrEmpty(signalName);
        ArgumentNullException.ThrowIfNull(callback);
        OnSignal += (name, payload) =>
        {
            if (string.Equals(name, signalName, StringComparison.Ordinal))
                callback(payload);
        };
    }

    // -----------------------------------------------------------------
    // Internal helpers (testable seams)
    // -----------------------------------------------------------------

    internal void ProcessSignalCrossings(float prev, float curr)
    {
        if (Timeline is null) return;
        if (curr <= prev) return; // backward / no advance: no signals

        // Lower bound is inclusive so a signal at the same time as the previous tick fires on
        // the first forward step. The fired-set guards against re-fire on subsequent ticks.
        // Spec section 6: "Signals at t = 0 fire on the first frame of playback."
        var signals = Timeline.Signals;
        for (int i = 0; i < signals.Count; i++)
        {
            var s = signals[i];
            if (s.Time >= prev && s.Time <= curr && _firedSignals.Add(i))
            {
                OnSignal?.Invoke(s.Name, s.Payload);
            }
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
            if (ResolveTargetEntity(track) is not EntityRef targetEntity) continue;
            // Method-call tracks use zero-duration clips. The actual binder dispatch lands
            // alongside the binder-emission commit; this loop maintains the fired-set
            // bookkeeping so seek behavior is correct from the start.
            var clips = track.Clips;
            for (int clipIndex = 0; clipIndex < clips.Count; clipIndex++)
            {
                var clip = clips[clipIndex];
                if (clip.Duration > 0f) continue;
                // Same inclusive-lower / inclusive-upper rule as signals so clips at t=0
                // fire on the first forward tick. Fired-set guards against re-fire.
                if (clip.StartTime < prev || clip.StartTime > curr) continue;

                long key = ((long)trackIndex << 32) | (uint)clipIndex;
                if (_firedMethodCallClips.Add(key))
                {
                    track.Binder?.OnClipEnter(targetEntity, clip);
                }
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
            if (track.Muted || track.Binder is null) continue;
            if (ResolveTargetEntity(track) is not EntityRef targetEntity) continue;
            foreach (var clip in track.Clips)
            {
                // Skip zero-duration clips here: their enter/exit collapses to a single
                // event handled by ProcessMethodCallClipCrossings.
                if (clip.Duration <= 0f) continue;

                bool entersAfterPrev = clip.StartTime > prev;
                bool entersAtIncludedBoundary = includeStartBoundary
                                                && AcaciaMath.Approximately(clip.StartTime, prev);
                if ((entersAfterPrev || entersAtIncludedBoundary) && clip.StartTime <= curr)
                    track.Binder.OnClipEnter(targetEntity, clip);

                if (clip.EndTime > prev && clip.EndTime <= curr)
                    track.Binder.OnClipExit(targetEntity, clip);
            }
        }
    }

    private void EvaluateValueTracks(float timelineTime)
    {
        if (Timeline is null) return;

        for (int i = 0; i < Timeline.Tracks.Count; i++)
        {
            var track = Timeline.Tracks[i];
            if (track.Muted || track.Binder is null) continue;
            if (ResolveTargetEntity(track) is not EntityRef targetEntity) continue;

            var active = TimelineSampler.FindActiveClips(track, timelineTime);
            if (active.Primary is null) continue;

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
            float primaryLocal = TimelineSampler.ClipLocalTime(active.Primary, timelineTime);
            float primaryNorm = TimelineSampler.ClipNormalizedTime(active.Primary, timelineTime);
            track.Binder.Evaluate(targetEntity, active.Primary, primaryLocal, primaryNorm);
        }
    }

    private EntityRef? ResolveTargetEntity(TimelineTrack track)
    {
        string targetPath = track.TargetPath;
        if (string.IsNullOrEmpty(targetPath) || targetPath == ".")
            return Entity;

        if (Entity.Inner.Bits == 0) return null;

        var owner = Node.TryFromEntity(Entity.Inner);
        if (owner is null) return null;

        return TimelineTargetResolver.Resolve(owner, targetPath)?.Entity;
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
