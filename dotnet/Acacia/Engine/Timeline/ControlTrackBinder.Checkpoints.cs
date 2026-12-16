using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

internal sealed partial class ControlTrackBinder
{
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
