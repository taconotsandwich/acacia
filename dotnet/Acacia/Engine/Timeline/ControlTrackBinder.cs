using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

/// <summary>Binder for <see cref="TimelineControlClip"/>.</summary>
/// <remarks>
/// An EnableEntity clip enables its target while it is entered: the first clip entered on a
/// target captures its enabled state and the last exit restores it.
/// </remarks>
internal sealed partial class ControlTrackBinder : ITimelineContextTrackBinder, ITimelineCheckpointBinder
{
    private readonly Dictionary<EntityRef, (bool Enabled, int Clips)> _enableCaptures = new();
    private readonly Func<EntityRef, bool> _getEnabled;
    private readonly Action<EntityRef, bool> _setEnabled;
    private readonly Func<AssetRef<NodeAsset>, Node> _spawn;
    private readonly Action<Node> _destroy;

    public ControlTrackBinder()
        : this(
            entity => new Node(entity.Inner).Enabled,
            (entity, enabled) => new Node(entity.Inner).Enabled = enabled,
            prefab => World.Spawn(prefab),
            node => node.Destroy()
        ) { }

    // Engine tests have no live world, so they replace the Node.Enabled, World.Spawn and
    // Node.Destroy calls.
    internal ControlTrackBinder(
        Func<EntityRef, bool> getEnabled,
        Action<EntityRef, bool> setEnabled,
        Func<AssetRef<NodeAsset>, Node> spawn,
        Action<Node> destroy
    )
    {
        _getEnabled = getEnabled;
        _setEnabled = setEnabled;
        _spawn = spawn;
        _destroy = destroy;
    }

    /// <summary>
    /// Prefabs spawned by this binder, keyed by clip id. Each <see cref="TimelinePlayer"/> owns
    /// its own binder, so one player's clip exit never destroys another player's spawn.
    /// </summary>
    internal Dictionary<TimelineClipId, Node> SpawnedPrefabs { get; } = new();

    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }

    public void Evaluate(TimelineEvaluationContext context, TimelineClip clip, float localTime, float normalizedTime)
    {
        if (clip is not TimelineControlClip control)
            throw new ArgumentException("ControlTrackBinder requires a TimelineControlClip.", nameof(clip));
        if (control.Mode is TimelineControlMode.DriveNestedTimeline or TimelineControlMode.DriveTimeControl)
            RequireTimeControl(context.Bindings, control.ControlledBindingId).SetTime(localTime);
    }

    public void OnClipEnter(TimelineEvaluationContext context, TimelineClip clip)
    {
        if (clip is not TimelineControlClip control)
            throw new ArgumentException("ControlTrackBinder requires a TimelineControlClip.", nameof(clip));
        switch (control.Mode)
        {
            case TimelineControlMode.EnableEntity:
                EnableEntity(context.Bindings, control.ControlledBindingId);
                break;
            case TimelineControlMode.SpawnPrefab:
                SpawnPrefab(context.Bindings, control.ControlledBindingId, control.Id);
                break;
            case TimelineControlMode.DriveNestedTimeline:
            case TimelineControlMode.DriveTimeControl:
                RequireTimeControl(context.Bindings, control.ControlledBindingId).Play();
                break;
            default:
                throw new ArgumentOutOfRangeException(nameof(clip), control.Mode, "Unknown timeline control mode.");
        }
    }

    public void OnClipExit(TimelineEvaluationContext context, TimelineClip clip)
    {
        if (clip is not TimelineControlClip control)
            throw new ArgumentException("ControlTrackBinder requires a TimelineControlClip.", nameof(clip));
        switch (control.Mode)
        {
            case TimelineControlMode.EnableEntity:
                RestoreEntity(context.Bindings, control.ControlledBindingId);
                break;
            case TimelineControlMode.SpawnPrefab:
                DestroyPrefab(control.Id);
                break;
            case TimelineControlMode.DriveNestedTimeline:
            case TimelineControlMode.DriveTimeControl:
                RequireTimeControl(context.Bindings, control.ControlledBindingId).Stop();
                break;
            default:
                throw new ArgumentOutOfRangeException(nameof(clip), control.Mode, "Unknown timeline control mode.");
        }
    }

    private void EnableEntity(TimelineBindingSet bindings, TimelineBindingId bindingId)
    {
        if (!bindings.TryGetEntity(bindingId, out var entity))
            throw new InvalidOperationException($"Timeline control binding '{bindingId}' is not assigned.");
        if (entity.Inner.Bits == 0)
            throw new InvalidOperationException($"Timeline control binding '{bindingId}' is empty.");
        _enableCaptures[entity] = _enableCaptures.TryGetValue(entity, out var capture)
            ? (capture.Enabled, capture.Clips + 1)
            : (_getEnabled(entity), 1);
        _setEnabled(entity, true);
    }

    private void RestoreEntity(TimelineBindingSet bindings, TimelineBindingId bindingId)
    {
        if (!bindings.TryGetEntity(bindingId, out var entity) || !_enableCaptures.TryGetValue(entity, out var capture))
            return;
        if (capture.Clips > 1)
        {
            _enableCaptures[entity] = (capture.Enabled, capture.Clips - 1);
            return;
        }
        _enableCaptures.Remove(entity);
        _setEnabled(entity, capture.Enabled);
    }

    private void SpawnPrefab(TimelineBindingSet bindings, TimelineBindingId bindingId, TimelineClipId clipId)
    {
        if (!bindings.TryGetAsset<NodeAsset>(bindingId, out var prefab) || prefab.IsEmpty)
            throw new InvalidOperationException($"Timeline prefab binding '{bindingId}' is not assigned.");
        if (SpawnedPrefabs.TryGetValue(clipId, out var existing))
            _destroy(existing);
        SpawnedPrefabs[clipId] = _spawn(prefab);
    }

    private void DestroyPrefab(TimelineClipId clipId)
    {
        if (!SpawnedPrefabs.Remove(clipId, out var spawned))
            return;
        _destroy(spawned);
    }

    private static ITimelineTimeControl RequireTimeControl(TimelineBindingSet bindings, TimelineBindingId bindingId)
    {
        if (bindings.TryGetTimeControl(bindingId, out var timeControl))
            return timeControl;
        throw new InvalidOperationException($"Timeline time-control binding '{bindingId}' is not assigned.");
    }

    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context)
    {
        var values = new Dictionary<EntityRef, bool>();
        foreach (var clip in context.Track.Clips)
        {
            if (clip is not TimelineControlClip control || control.Mode == TimelineControlMode.SpawnPrefab)
                throw new NotSupportedException(
                    "Spawned gameplay entities cannot be rewound by a timeline checkpoint."
                );
            if (control.Mode != TimelineControlMode.EnableEntity)
                continue;
            if (!context.Bindings.TryGetEntity(control.ControlledBindingId, out var entity))
                throw new InvalidOperationException("Control checkpoint target is missing.");
            values.TryAdd(entity, _getEnabled(entity));
        }
        return new Checkpoint(this, new(_enableCaptures), values);
    }

    private sealed class Checkpoint(
        ControlTrackBinder binder,
        Dictionary<EntityRef, (bool Enabled, int Clips)> captures,
        Dictionary<EntityRef, bool> values
    ) : ITimelineTrackCheckpoint
    {
        public void Validate(TimelineEvaluationContext context)
        {
            foreach (var entity in values.Keys)
                _ = binder._getEnabled(entity);
        }

        public void Restore(TimelineEvaluationContext context)
        {
            binder._enableCaptures.Clear();
            foreach (var pair in captures)
                binder._enableCaptures.Add(pair.Key, pair.Value);
            foreach (var pair in values)
                binder._setEnabled(pair.Key, pair.Value);
        }
    }
}
