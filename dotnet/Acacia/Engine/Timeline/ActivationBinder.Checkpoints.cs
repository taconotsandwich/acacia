using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

internal sealed partial class ActivationBinder
{
    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context)
    {
        if (!context.Bindings.TryGetEntity(context.Track.BindingId, out var entity))
            throw new InvalidOperationException("Activation checkpoint target is missing.");
        return new Checkpoint(
            this,
            entity,
            _getEnabled(entity),
            _captures.ToDictionary(pair => pair.Key, pair => (pair.Value.Enabled, pair.Value.Clips.ToArray()))
        );
    }

    private sealed class Checkpoint(
        ActivationBinder binder,
        EntityRef entity,
        bool enabled,
        Dictionary<EntityRef, (bool Enabled, TimelineActivationClip[] Clips)> captures
    ) : ITimelineTrackCheckpoint
    {
        public void Validate(TimelineEvaluationContext context) => _ = binder._getEnabled(entity);

        public void Restore(TimelineEvaluationContext context)
        {
            binder._captures.Clear();
            foreach (var (target, capture) in captures)
                binder._captures.Add(target, (capture.Enabled, new(capture.Clips)));
            binder._setEnabled(entity, enabled);
        }
    }
}
