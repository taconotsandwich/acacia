using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

internal sealed partial class AnimationOverrideBinder
{
    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context)
    {
        if (!context.Bindings.TryGetEntity(context.Track.BindingId, out var entity))
            throw new InvalidOperationException("Animation override binding is missing.");
        var values = new Dictionary<string, float>(StringComparer.Ordinal);
        foreach (var clip in context.Track.Clips)
        {
            if (clip is not TimelineAnimationOverrideClip animation)
                throw new NotSupportedException("Animation override checkpoint requires animation clips.");
            values.TryAdd(animation.ParameterName, _read(entity, animation.ParameterName));
        }
        return new Checkpoint(this, entity, new(Snapshots), values);
    }

    private sealed class Checkpoint(
        AnimationOverrideBinder binder,
        EntityRef entity,
        Dictionary<TimelineClipId, float> snapshots,
        Dictionary<string, float> values
    ) : ITimelineTrackCheckpoint
    {
        public void Validate(TimelineEvaluationContext context)
        {
            foreach (var name in values.Keys)
                _ = binder._read(entity, name);
        }

        public void Restore(TimelineEvaluationContext context)
        {
            binder.Snapshots.Clear();
            foreach (var pair in snapshots)
                binder.Snapshots.Add(pair.Key, pair.Value);
            foreach (var pair in values)
                binder._write(entity, pair.Key, pair.Value);
        }
    }
}
