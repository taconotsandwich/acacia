using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

/// <summary>
/// AcaciaScript that plays a <see cref="TimelineAsset"/> on its owning entity. Holds all
/// per-entity playback state (current time, fired-marker set, fired-method-call set, entered-clip
/// set, and one <see cref="ITrackBinder"/> per track) and invokes those binders through
/// <see cref="TimelineSampler"/> each frame. Sole runtime entry point for timeline evaluation.
/// </summary>
/// <remarks>
/// <para>
/// The per-frame logic is exposed as an internal <c>Tick(float deltaTime)</c> seam so unit
/// tests can drive playback with synthetic deltas without standing up the engine. The
/// engine's IUpdate hook is a thin shell over <c>Tick</c>.
/// </para>
/// <para>
/// Every clip the player enters gets exactly one exit: when the head leaves it, or when the
/// player stops, finishes, is disabled or destroyed, or replaces its timeline. A callback that
/// throws does not stop the others; the player commits its state first and then rethrows.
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

    [SerializeField]
    private float _speed = 1f;

    [SerializeField]
    private float _weight = 1f;

    [SerializeField]
    private WrapMode _wrapMode = WrapMode.Once;

    [SerializeField]
    private float _initialTime = 0f;

    /// <summary>Playback direction for PingPong mode. +1 forward, -1 backward.</summary>
    private int _direction = 1;

    private TimelineDefinition? _timeline;

    /// <summary>
    /// The timeline this player drives, as <see cref="SetTimeline(TimelineAsset, TimelineBindingSet)"/>
    /// assigned it.
    /// </summary>
    internal TimelineDefinition? Timeline
    {
        get => _timeline;
        private set => _timeline = value;
    }

    /// <summary>Runtime values assigned to the timeline's authored binding slots.</summary>
    public TimelineBindingSet? Bindings { get; private set; }

    /// <summary>
    /// Binders this player created for the assigned timeline, indexed like
    /// <see cref="TimelineDefinition.Tracks"/>. Null entries mark track types with no registered binder.
    /// </summary>
    internal IReadOnlyList<ITrackBinder?> Binders => _binders;

    /// <summary>
    /// Assign the reusable timeline asset and the runtime binding values used to play it. The
    /// player creates its own binder for every track, so players sharing one asset never share
    /// binder state. Binders start loading the assets their tracks reference here. The binders
    /// this call replaces exit their entered clips, the player releases every property it drives,
    /// and then the binders release their assets; the new timeline's clips at the playback head
    /// enter on the next update.
    /// </summary>
    /// <exception cref="ArgumentException"><paramref name="asset"/> holds no loaded timeline.</exception>
    public void SetTimeline(TimelineAsset asset, TimelineBindingSet bindings)
    {
        ArgumentNullException.ThrowIfNull(asset);
        SetTimeline(
            asset.Timeline
                ?? throw new ArgumentException("The timeline asset holds no loaded timeline.", nameof(asset)),
            bindings
        );
    }

    internal void SetTimeline(TimelineDefinition asset, TimelineBindingSet bindings)
    {
        var failures = new CallbackFailures();
        AssignTimeline(asset, bindings, retainAuthoredSource: false, ref failures);
        failures.ThrowIfAny();
    }

    private void AssignTimeline(
        TimelineDefinition asset,
        TimelineBindingSet bindings,
        bool retainAuthoredSource,
        ref CallbackFailures failures
    )
    {
        ArgumentNullException.ThrowIfNull(asset);
        ArgumentNullException.ThrowIfNull(bindings);
        if (IsReplaying)
            throw new InvalidOperationException("Cannot replace a timeline during checkpoint replay.");

        var binders = TimelineRegistry.CreateBinders(asset);
        // Load before releasing the replaced binders so an asset both timelines use stays loaded.
        for (int i = 0; i < binders.Length; i++)
        {
            if (binders[i] is ITrackAssetOwner owner)
                owner.LoadAssets(asset.Tracks[i]);
        }
        ExitAllClips(ref failures);
        ReleaseAllProperties(ref failures);
        ReleaseBinderAssets();
        Timeline = asset;
        Bindings = bindings;
        _binders = binders;
        _trackMuted = new bool[asset.Tracks.Count];
        if (!retainAuthoredSource)
            ReleaseAuthoredSource();
        ResolveMarkerHandlers(asset, _markerHandlers);
        _reconcilePending = true;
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

    /// <summary>Validate the assigned asset and binding set. Returns an error when none is assigned.</summary>
    internal IReadOnlyList<TimelineValidationDiagnostic> Validate()
    {
        // SetTimeline assigns both together and rejects a null binding set.
        if (Timeline is not { } timeline || Bindings is not { } bindings)
        {
            return new[]
            {
                new TimelineValidationDiagnostic(
                    TimelineDiagnosticSeverity.Error,
                    "TimelineMissing",
                    "timeline player has no timeline assigned"
                ),
            };
        }

        return TimelineValidator.Validate(timeline, bindings, _binders);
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
        TimelineDefinition asset,
        Dictionary<MarkerTypeId, ITimelineMarkerHandler> handlers
    )
    {
        handlers.Clear();
        foreach (var marker in asset.Markers)
        {
            if (handlers.ContainsKey(marker.TypeId))
                continue;
            if (TimelineRegistry.TryCreateMarkerHandler(marker.TypeId, out var handler) && handler is not null)
                handlers[marker.TypeId] = handler;
        }
    }

    /// <summary>How playback wraps at the end of the timeline.</summary>
    public WrapMode WrapMode
    {
        get => _wrapMode;
        set => _wrapMode = value;
    }

    /// <summary>Global speed multiplier applied to every <see cref="IUpdate.Update"/>'s delta time.</summary>
    public float Speed
    {
        get => _speed;
        set => _speed = value;
    }

    /// <summary>Time offset at which playback begins when <see cref="Play"/> is called.</summary>
    public float InitialTime
    {
        get => _initialTime;
        set => _initialTime = value;
    }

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

    /// <summary>Implements <see cref="IUpdate"/>. Delegates to <see cref="TickLoggingFailures"/>.</summary>
    void IUpdate.Update()
    {
        if (State == PlaybackState.Playing && Entity.Bits != 0 && !IsAlive)
        {
            Stop();
            return;
        }
        TickLoggingFailures(Time.DeltaTime);
    }

    /// <summary>
    /// <see cref="Tick"/>, logging what its callbacks threw to the console. A tick commits its
    /// playback whatever they throw, so a person sees there why the timeline went quiet, rather
    /// than the script host writing it to stderr. An engine access error still goes to the host.
    /// </summary>
    internal void TickLoggingFailures(float deltaTime)
    {
        try
        {
            Tick(deltaTime);
        }
        catch (AggregateException failures)
        {
            foreach (var failure in failures.InnerExceptions)
                _errorSink($"TimelinePlayer on {Entity}: {failure}");
        }
        catch (Exception failure) when (failure is not EngineAccessException)
        {
            _errorSink($"TimelinePlayer on {Entity}: {failure}");
        }
    }

    /// <summary>
    /// Implements <see cref="ILateUpdate"/>. Triggers the blend coordinator's flush so weighted
    /// blends from every player that updated this frame are applied exactly once. The first
    /// flush in a frame clears the queue; subsequent calls from other players are no-ops.
    /// </summary>
    void ILateUpdate.LateUpdate() => TimelineBlendCoordinator.Flush();

    /// <summary>
    /// Advance playback by <paramref name="deltaTime"/> seconds. Exposed as an internal seam so
    /// tests can drive the player deterministically without an engine loop.
    /// </summary>
    internal void Tick(float deltaTime)
    {
        if (_ticking)
            throw new InvalidOperationException("Timeline tick cannot reenter.");
        _ticking = true;
        try
        {
            TickCore(deltaTime);
        }
        finally
        {
            _ticking = false;
        }
    }

    private void TickCore(float deltaTime)
    {
        RefreshAuthoredTimeline();
        if (State != PlaybackState.Playing)
            return;

        if (Timeline is null)
            return;

        float effectiveDelta = deltaTime * _speed * _direction;
        var failures = new CallbackFailures();
        float newTime;
        bool finished = false;

        switch (WrapMode)
        {
            case WrapMode.Once:
                newTime = AdvanceOnce(effectiveDelta, out finished, ref failures);
                break;

            case WrapMode.Loop:
                newTime = AdvanceLoop(effectiveDelta, ref failures);
                break;

            case WrapMode.PingPong:
                newTime = AdvancePingPong(effectiveDelta, ref failures);
                break;

            default:
                failures.Add(
                    new ArgumentOutOfRangeException(nameof(WrapMode), WrapMode, "Unsupported timeline wrap mode.")
                );
                Stop(ref failures);
                failures.ThrowIfAny();
                return;
        }

        EvaluateValueTracks(newTime, ref failures);

        _previousTime = _currentTime;
        _currentTime = newTime;

        // A finished timeline holds only properties still contributing at its endpoint.
        if (State == PlaybackState.Stopped)
            ReleaseAllProperties(ref failures);
        else
        {
            if (finished)
                HoldEndingProperties(newTime, ref failures);
            ReleaseUnclaimedProperties(ref failures);
        }
        if (finished)
            State = PlaybackState.Stopped;
        // Also covers a callback that stopped the player during this tick.
        if (State == PlaybackState.Stopped)
            ExitAllClips(ref failures);
        if (finished && !SuppressReplayEvents)
        {
            try
            {
                OnFinished?.Invoke();
            }
            catch (Exception exception)
            {
                failures.Add(exception);
            }
        }
        failures.ThrowIfAny();
    }

    private void ProcessAllCrossings(float prev, float curr, ref CallbackFailures failures)
    {
        ProcessMarkerCrossings(prev, curr, ref failures);
        ProcessMethodCallClipCrossings(prev, curr, ref failures);
        ProcessClipCrossings(prev, curr, ref failures);
    }

    private float AdvanceOnce(float effectiveDelta, out bool finished, ref CallbackFailures failures)
    {
        BeginTravel(_currentTime, ref failures);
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
        ProcessAllCrossings(_currentTime, newTime, ref failures);
        return newTime;
    }

    private float AdvanceLoop(float effectiveDelta, ref CallbackFailures failures)
    {
        if (Timeline is null)
            return _currentTime;
        float duration = Timeline.Duration;
        if (duration <= 0f)
        {
            BeginTravel(0f, ref failures);
            return 0f;
        }

        float current = NormalizeLoopTime(_currentTime, duration);
        BeginTravel(current, ref failures);
        if (effectiveDelta >= 0f)
            return AdvanceLoopForward(current, effectiveDelta, duration, ref failures);
        return AdvanceLoopBackward(current, -effectiveDelta, duration, ref failures);
    }

    private float AdvanceLoopForward(float current, float remaining, float duration, ref CallbackFailures failures)
    {
        while (remaining > 0f)
        {
            float toEnd = duration - current;
            if (toEnd <= 0f)
            {
                current = WrapLoop(0f, ref failures);
                continue;
            }

            if (remaining < toEnd)
            {
                float next = current + remaining;
                ProcessAllCrossings(current, next, ref failures);
                return next;
            }

            ProcessAllCrossings(current, duration, ref failures);
            remaining -= toEnd;
            current = WrapLoop(0f, ref failures);
        }
        return current;
    }

    private float AdvanceLoopBackward(float current, float remaining, float duration, ref CallbackFailures failures)
    {
        while (remaining > 0f)
        {
            if (current <= 0f)
            {
                current = WrapLoop(duration, ref failures);
                continue;
            }

            if (remaining <= current)
            {
                float next = current - remaining;
                ProcessAllCrossings(current, next, ref failures);
                return next;
            }

            remaining -= current;
            ProcessAllCrossings(current, 0f, ref failures);
            current = WrapLoop(duration, ref failures);
        }
        return current;
    }

    /// <summary>
    /// Jump the head to the other end of the loop: markers and method calls may fire again, and
    /// the entered clips follow the jump.
    /// </summary>
    private float WrapLoop(float time, ref CallbackFailures failures)
    {
        ClearLoopFiredSets();
        ReconcileEnteredClips(time, ref failures);
        return time;
    }
}
