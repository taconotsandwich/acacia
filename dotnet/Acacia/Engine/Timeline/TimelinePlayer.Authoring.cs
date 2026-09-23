namespace Acacia.Engine.Timeline;

public partial class TimelinePlayer
{
    [SerializeField]
    private AssetRef<TimelineDataAsset> _timelineAsset;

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
    private Dictionary<string, AssetRef<TimelineDataAsset>>? _timelineBindings;
#pragma warning restore CS0649

    /// <summary>
    /// Authored timeline asset that <see cref="Start"/> loads and binds, unless code already
    /// assigned a timeline with <see cref="SetTimeline"/>.
    /// </summary>
    public AssetRef<TimelineDataAsset> TimelineAssetRef
    {
        get => _timelineAsset;
        set => _timelineAsset = value;
    }

    /// <summary>If true, <see cref="Start"/> calls <see cref="Play"/> when no error diagnostic is found.</summary>
    public bool PlayOnStart
    {
        get => _playOnStart;
        set => _playOnStart = value;
    }

    /// <summary>Diagnostics from the load, binding and validation pass of <see cref="Start"/>.</summary>
    public IReadOnlyList<TimelineValidationDiagnostic> StartDiagnostics { get; private set; } =
        Array.Empty<TimelineValidationDiagnostic>();

    // Unit tests capture start errors here instead of calling the native log.
    private static Action<string> s_errorSink = LogError;

    internal static void SetErrorSinkForTests(Action<string>? errorSink) =>
        s_errorSink = errorSink ?? LogError;

    private static void LogError(string message) => Debug.LogError(message, "Timeline");

    /// <summary>
    /// Implements <see cref="IStart"/>. Loads <see cref="TimelineAssetRef"/> with the authored binding
    /// assignments, then honors <see cref="PlayOnStart"/>. Errors are logged and block playback.
    /// </summary>
    public void Start() =>
        StartWithAssignments(_nodeBindings, _timeControlBindings, _assetBindings, _timelineBindings);

    internal void StartWithAssignments(
        IReadOnlyDictionary<string, Node?>? nodes,
        IReadOnlyDictionary<string, TimelinePlayer?>? timeControls,
        IReadOnlyDictionary<string, AssetRef<NodeAsset>>? assets,
        IReadOnlyDictionary<string, AssetRef<TimelineDataAsset>>? timelines)
    {
        var diagnostics = new List<TimelineValidationDiagnostic>();
        if (!_timelineAsset.IsEmpty && Timeline is null)
        {
            if (LoadTimeline(_timelineAsset, null, diagnostics) is { } asset)
            {
                SetTimeline(asset, ResolveBindings(asset, nodes, timeControls, assets, timelines, diagnostics));
                diagnostics.AddRange(Validate());
            }
        }
        else if (PlayOnStart)
        {
            diagnostics.AddRange(Validate());
        }

        StartDiagnostics = diagnostics;
        bool hasError = false;
        foreach (var diagnostic in diagnostics)
        {
            if (diagnostic.Severity != TimelineDiagnosticSeverity.Error) continue;
            hasError = true;
            s_errorSink($"TimelinePlayer on {Entity}: {diagnostic.Message}");
        }
        if (PlayOnStart && !hasError) Play();
    }

    // Binds only the assignments that resolve; the validator reports every required slot left unbound.
    private static TimelineBindingSet ResolveBindings(
        TimelineAsset asset,
        IReadOnlyDictionary<string, Node?>? nodes,
        IReadOnlyDictionary<string, TimelinePlayer?>? timeControls,
        IReadOnlyDictionary<string, AssetRef<NodeAsset>>? assets,
        IReadOnlyDictionary<string, AssetRef<TimelineDataAsset>>? timelines,
        List<TimelineValidationDiagnostic> diagnostics)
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

    private static TimelineAsset? LoadTimeline(
        AssetRef<TimelineDataAsset> asset,
        TimelineBindingId? bindingId,
        List<TimelineValidationDiagnostic> diagnostics)
    {
        using var handle = Assets.Load(asset);
        if (handle.IsLoaded && handle.Asset.Timeline is { } timeline)
            return timeline;

        diagnostics.Add(new(
            TimelineDiagnosticSeverity.Error,
            "TimelineLoadFailed",
            $"timeline asset '{asset}' could not be loaded: {handle.Error ?? "it built no timeline"}",
            BindingId: bindingId));
        return null;
    }
}
