namespace Acacia.Engine.Timeline;

public partial class TimelinePlayer
{
    private AuthoredTimelineSource? _authoredSource;

    private sealed record AuthoredTimelineSource(
        AssetHandle<TimelineAsset> Handle,
        IReadOnlyDictionary<string, Node?>? Nodes,
        IReadOnlyDictionary<string, TimelinePlayer?>? TimeControls,
        IReadOnlyDictionary<string, AssetRef<NodeAsset>>? Assets,
        IReadOnlyDictionary<string, AssetRef<TimelineAsset>>? Timelines
    );

    [SerializeField]
    private AssetRef<TimelineAsset> _timelineAsset;

    [SerializeField]
    private bool _playOnStart;

    // Authored binding assignments keyed by binding slot id, one map per value kind: Entity and
    // CameraRig slots take scene nodes, TimeControl slots take timeline players, Asset slots take
    // prefabs, and Timeline slots take timeline assets.
#pragma warning disable CS0649 // Only the scene loader assigns them, through the woven field storage.
    [SerializeField]
    private Dictionary<string, Node?>? _nodeBindings;

    [SerializeField]
    private Dictionary<string, TimelinePlayer?>? _timeControlBindings;

    [SerializeField]
    private Dictionary<string, AssetRef<NodeAsset>>? _assetBindings;

    [SerializeField]
    private Dictionary<string, AssetRef<TimelineAsset>>? _timelineBindings;
#pragma warning restore CS0649

    /// <summary>
    /// Authored timeline asset that <see cref="IStart.Start"/> loads and binds, unless code already
    /// assigned a timeline with <see cref="SetTimeline(TimelineAsset, TimelineBindingSet)"/>.
    /// </summary>
    public AssetRef<TimelineAsset> TimelineAssetRef
    {
        get => _timelineAsset;
        set => _timelineAsset = value;
    }

    /// <summary>
    /// If true, <see cref="IStart.Start"/> calls <see cref="Play"/> when no error diagnostic is found.
    /// </summary>
    public bool PlayOnStart
    {
        get => _playOnStart;
        set => _playOnStart = value;
    }

    /// <summary>Diagnostics from the latest authored load or hot-reload binding and validation pass.</summary>
    internal IReadOnlyList<TimelineValidationDiagnostic> StartDiagnostics { get; private set; } =
        Array.Empty<TimelineValidationDiagnostic>();

    // Unit tests capture the errors the player logs here instead of calling the native log.
    private static Action<string> _errorSink = LogError;

    internal static void SetErrorSinkForTests(Action<string>? errorSink) => _errorSink = errorSink ?? LogError;

    private static void LogError(string message) => Debug.LogError(message, "Timeline");

    /// <summary>
    /// Implements <see cref="IStart"/>. Loads <see cref="TimelineAssetRef"/> with the authored binding
    /// assignments, then honors <see cref="PlayOnStart"/>. Errors are logged and block playback.
    /// </summary>
    void IStart.Start() => StartWithAssignments(_nodeBindings, _timeControlBindings, _assetBindings, _timelineBindings);

    internal void StartWithAssignments(
        IReadOnlyDictionary<string, Node?>? nodes,
        IReadOnlyDictionary<string, TimelinePlayer?>? timeControls,
        IReadOnlyDictionary<string, AssetRef<NodeAsset>>? assets,
        IReadOnlyDictionary<string, AssetRef<TimelineAsset>>? timelines
    )
    {
        var diagnostics = new List<TimelineValidationDiagnostic>();
        if (!_timelineAsset.IsEmpty && Timeline is null)
        {
            if (OpenTimeline(_timelineAsset, null, diagnostics) is { } handle)
            {
                try
                {
                    var asset = handle.Asset.Timeline!;
                    SetTimeline(asset, ResolveBindings(asset, nodes, timeControls, assets, timelines, diagnostics));
                    _authoredSource = new(handle, nodes, timeControls, assets, timelines);
                    diagnostics.AddRange(Validate());
                }
                catch
                {
                    handle.Dispose();
                    throw;
                }
            }
        }
        else if (PlayOnStart)
        {
            diagnostics.AddRange(Validate());
        }

        bool hasError = ReportAuthoredDiagnostics(diagnostics);
        if (PlayOnStart && !hasError)
            Play();
    }

    private bool ReportAuthoredDiagnostics(List<TimelineValidationDiagnostic> diagnostics)
    {
        StartDiagnostics = diagnostics;
        bool hasError = false;
        foreach (var diagnostic in diagnostics)
        {
            if (diagnostic.Severity != TimelineDiagnosticSeverity.Error)
                continue;
            hasError = true;
            _errorSink($"TimelinePlayer on {Entity}: {diagnostic.Message}");
        }
        return hasError;
    }

    private void RefreshAuthoredTimeline()
    {
        if (
            _authoredSource is not { } source
            || !source.Handle.IsLoaded
            || source.Handle.Asset.Timeline is not { } asset
            || ReferenceEquals(asset, Timeline)
        )
            return;

        var diagnostics = new List<TimelineValidationDiagnostic>();
        var failures = new CallbackFailures();
        try
        {
            var bindings = ResolveBindings(
                asset,
                source.Nodes,
                source.TimeControls,
                source.Assets,
                source.Timelines,
                diagnostics
            );
            AssignTimeline(asset, bindings, retainAuthoredSource: true, ref failures);
            _firedMarkers.Clear();
            _firedMethodCallClips.Clear();
            diagnostics.AddRange(Validate());
            if (ReportAuthoredDiagnostics(diagnostics))
                Stop(ref failures);
        }
        catch (Exception exception)
        {
            // A broken factory or asset owner must not fail again on every frame.
            failures.Add(exception);
            ReleaseAuthoredSource();
            Stop(ref failures);
        }
        failures.ThrowIfAny();
    }

    private void ReleaseAuthoredSource()
    {
        _authoredSource?.Handle.Dispose();
        _authoredSource = null;
    }

    // Binds only the assignments that resolve; the validator reports every required slot left unbound.
    private static TimelineBindingSet ResolveBindings(
        TimelineDefinition asset,
        IReadOnlyDictionary<string, Node?>? nodes,
        IReadOnlyDictionary<string, TimelinePlayer?>? timeControls,
        IReadOnlyDictionary<string, AssetRef<NodeAsset>>? assets,
        IReadOnlyDictionary<string, AssetRef<TimelineAsset>>? timelines,
        List<TimelineValidationDiagnostic> diagnostics
    )
    {
        var bindings = new TimelineBindingSet();
        foreach (var slot in asset.Bindings)
        {
            string key = slot.Id.Value;
            switch (slot.Kind)
            {
                case TimelineBindingKind.Entity when nodes?.GetValueOrDefault(key) is { } node:
                    bindings.BindEntity(slot.Id, node.Entity);
                    break;
                case TimelineBindingKind.CameraRig when nodes?.GetValueOrDefault(key) is { } rig:
                    bindings.BindCameraRig(slot.Id, new TimelineCameraRigRef(rig.Entity));
                    break;
                case TimelineBindingKind.TimeControl when timeControls?.GetValueOrDefault(key) is { } player:
                    bindings.BindTimeControl(slot.Id, player);
                    break;
                case TimelineBindingKind.Asset when assets?.GetValueOrDefault(key) is { IsEmpty: false } prefab:
                    bindings.BindAsset(slot.Id, prefab);
                    break;
                case TimelineBindingKind.Timeline
                    when timelines?.GetValueOrDefault(key) is { IsEmpty: false } nested
                        && LoadTimeline(nested, slot.Id, diagnostics) is { } timeline:
                    bindings.BindTimeline(slot.Id, timeline);
                    break;
            }
        }
        return bindings;
    }

    private static TimelineDefinition? LoadTimeline(
        AssetRef<TimelineAsset> asset,
        TimelineBindingId? bindingId,
        List<TimelineValidationDiagnostic> diagnostics
    )
    {
        using var handle = OpenTimeline(asset, bindingId, diagnostics);
        return handle?.Asset.Timeline;
    }

    private static AssetHandle<TimelineAsset>? OpenTimeline(
        AssetRef<TimelineAsset> asset,
        TimelineBindingId? bindingId,
        List<TimelineValidationDiagnostic> diagnostics
    )
    {
        var handle = Assets.Load(asset);
        if (handle.IsLoaded && handle.Asset.Timeline is not null)
            return handle;

        diagnostics.Add(
            new(
                TimelineDiagnosticSeverity.Error,
                "TimelineLoadFailed",
                $"timeline asset '{asset}' could not be loaded: {handle.Error ?? "it built no timeline"}",
                BindingId: bindingId
            )
        );
        handle.Dispose();
        return null;
    }
}
