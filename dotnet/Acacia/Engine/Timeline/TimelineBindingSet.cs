namespace Acacia.Engine.Timeline;

/// <summary>Runtime values assigned to a timeline asset's binding slots.</summary>
public sealed class TimelineBindingSet
{
    internal ulong Revision { get; private set; }
    private readonly Dictionary<TimelineBindingId, Entity> _entities = new();
    private readonly Dictionary<TimelineBindingId, TimelineDefinition> _timelines = new();
    private readonly Dictionary<TimelineBindingId, object> _assets = new();
    private readonly Dictionary<TimelineBindingId, TimelineCameraRigRef> _cameraRigs = new();
    private readonly Dictionary<TimelineBindingId, ITimelineTimeControl> _timeControls = new();

    /// <summary>Bind an entity slot and return this set for fluent construction.</summary>
    public TimelineBindingSet BindEntity(TimelineBindingId id, Entity entity)
    {
        _entities[id] = entity;
        Revision++;
        return this;
    }

    /// <summary>Try to read an entity binding by authored binding slot id.</summary>
    public bool TryGetEntity(TimelineBindingId id, out Entity entity) => _entities.TryGetValue(id, out entity);

    /// <summary>Bind a timeline asset slot and return this set for fluent construction.</summary>
    /// <exception cref="ArgumentException"><paramref name="timeline"/> holds no loaded timeline.</exception>
    public TimelineBindingSet BindTimeline(TimelineBindingId id, TimelineAsset timeline)
    {
        ArgumentNullException.ThrowIfNull(timeline);
        return BindTimeline(
            id,
            timeline.Timeline
                ?? throw new ArgumentException("The timeline asset holds no loaded timeline.", nameof(timeline))
        );
    }

    internal TimelineBindingSet BindTimeline(TimelineBindingId id, TimelineDefinition timeline)
    {
        ArgumentNullException.ThrowIfNull(timeline);
        _timelines[id] = timeline;
        Revision++;
        return this;
    }

    /// <summary>Try to read a timeline asset binding by authored binding slot id.</summary>
    internal bool TryGetTimeline(TimelineBindingId id, out TimelineDefinition timeline) =>
        _timelines.TryGetValue(id, out timeline!);

    /// <summary>True when a timeline asset has been assigned for the authored binding slot id.</summary>
    public bool HasTimeline(TimelineBindingId id) => _timelines.ContainsKey(id);

    /// <summary>Bind an asset slot and return this set for fluent construction.</summary>
    public TimelineBindingSet BindAsset<TAsset>(TimelineBindingId id, AssetRef<TAsset> asset)
        where TAsset : Asset
    {
        _assets[id] = asset;
        Revision++;
        return this;
    }

    /// <summary>Try to read an asset binding by authored binding slot id.</summary>
    public bool TryGetAsset<TAsset>(TimelineBindingId id, out AssetRef<TAsset> asset)
        where TAsset : Asset
    {
        if (_assets.TryGetValue(id, out var boxed) && boxed is AssetRef<TAsset> typed)
        {
            asset = typed;
            return true;
        }
        asset = AssetRef<TAsset>.Empty;
        return false;
    }

    /// <summary>True when an asset has been assigned for the authored binding slot id.</summary>
    public bool HasAsset(TimelineBindingId id) => _assets.ContainsKey(id);

    /// <summary>Bind a camera-rig slot and return this set for fluent construction.</summary>
    public TimelineBindingSet BindCameraRig(TimelineBindingId id, TimelineCameraRigRef rig)
    {
        _cameraRigs[id] = rig;
        Revision++;
        return this;
    }

    /// <summary>Try to read a camera-rig binding by authored binding slot id.</summary>
    public bool TryGetCameraRig(TimelineBindingId id, out TimelineCameraRigRef rig) =>
        _cameraRigs.TryGetValue(id, out rig);

    /// <summary>True when a camera rig has been assigned for the authored binding slot id.</summary>
    public bool HasCameraRig(TimelineBindingId id) => _cameraRigs.ContainsKey(id);

    /// <summary>Bind a time-control slot and return this set for fluent construction.</summary>
    public TimelineBindingSet BindTimeControl(TimelineBindingId id, ITimelineTimeControl timeControl)
    {
        ArgumentNullException.ThrowIfNull(timeControl);
        _timeControls[id] = timeControl;
        Revision++;
        return this;
    }

    /// <summary>Try to read a time-control binding by authored binding slot id.</summary>
    public bool TryGetTimeControl(TimelineBindingId id, out ITimelineTimeControl timeControl) =>
        _timeControls.TryGetValue(id, out timeControl!);

    /// <summary>True when a time-control object has been assigned for the authored binding slot id.</summary>
    public bool HasTimeControl(TimelineBindingId id) => _timeControls.ContainsKey(id);
}
