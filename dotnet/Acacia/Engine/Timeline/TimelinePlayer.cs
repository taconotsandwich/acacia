namespace Acacia.Engine.Timeline;

/// <summary>
/// AcaciaScript that drives a <see cref="TimelineAsset"/> on its owning entity. Holds all
/// per-entity playback state (current time, fired-marker set, fired-method-call set, and one
/// <see cref="ITrackBinder"/> per track) and invokes those binders through
/// <see cref="TimelineSampler"/> each frame. Sole runtime entry point for timeline evaluation.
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
[Icon(EditorIcons.Film)]
public partial class TimelinePlayer : AcaciaScript, IUpdate, IStart, ILateUpdate, ITimelineTimeControl
{
    private readonly HashSet<int> _firedMarkers = new();
    private readonly HashSet<long> _firedMethodCallClips = new();
    private readonly Dictionary<MarkerTypeId, ITimelineMarkerHandler> _markerHandlers = new();
    private ITrackBinder?[] _binders = Array.Empty<ITrackBinder?>();

    private float _currentTime;
    private float _previousTime;
    private float _speed = 1f;
    private float _weight = 1f;
    private bool _includeLifecycleStartBoundary;
    /// <summary>Playback direction for PingPong mode. +1 forward, -1 backward.</summary>
    private int _direction = 1;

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

    /// <summary>
    /// Binders this player created for the assigned timeline, indexed like
    /// <see cref="TimelineAsset.Tracks"/>. Null entries mark track types with no registered binder.
    /// </summary>
    internal IReadOnlyList<ITrackBinder?> Binders => _binders;

    /// <summary>
    /// Assign the reusable timeline asset and the runtime binding values used to play it. The
    /// player creates its own binder for every track, so players sharing one asset never share
    /// binder state. Binders start loading the assets their tracks reference here, and the
    /// binders this call replaces release theirs.
    /// </summary>
    public void SetTimeline(TimelineAsset asset, TimelineBindingSet bindings)
    {
        ArgumentNullException.ThrowIfNull(asset);
        ArgumentNullException.ThrowIfNull(bindings);

        var binders = TimelineRegistry.CreateBinders(asset);
        // Load before releasing the replaced binders so an asset both timelines use stays loaded.
        for (int i = 0; i < binders.Length; i++)
        {
            if (binders[i] is ITrackAssetOwner owner)
                owner.LoadAssets(asset.Tracks[i]);
        }
        ReleaseBinderAssets();
        Timeline = asset;
        Bindings = bindings;
        _binders = binders;
        ResolveMarkerHandlers(asset, _markerHandlers);
    }

    /// <summary>Release the assets the current binders hold.</summary>
    private void ReleaseBinderAssets()
    {
        foreach (var binder in _binders)
        {
            if (binder is ITrackAssetOwner owner)
                owner.ReleaseAssets();
        }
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
            ? TimelineValidator.Validate(Timeline, _binders)
            : TimelineValidator.Validate(Timeline, Bindings, _binders);
    }

    /// <summary>Validate the assigned timeline and throw when any error is present.</summary>
    public void ValidateOrThrow()
    {
        var diagnostics = Validate();
        foreach (var diagnostic in diagnostics)
            if (diagnostic.Severity == TimelineDiagnosticSeverity.Error)
                throw new InvalidOperationException(diagnostic.Message);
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
}
