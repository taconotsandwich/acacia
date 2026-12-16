using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

internal sealed partial class AudioTrackBinder
{
    /// <summary>
    /// Capture logical clip residency, not device cursors or voice handles. Restore
    /// stops this binder's voices and queues entered clips for the next normal tick.
    /// </summary>
    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context)
    {
        var target = ResolveTarget(context);
        _output.Validate(target);
        foreach (var sound in _sounds.Values)
            if (sound.HasFailed)
                throw new InvalidOperationException("Cannot checkpoint failed timeline audio.");
        return new Checkpoint(this, target, new(_entered), new(_sounds));
    }

    private sealed class Checkpoint(
        AudioTrackBinder binder,
        EntityRef target,
        Dictionary<TimelineAudioClip, EntityRef> entered,
        Dictionary<AssetId, AssetHandle<AudioClipAsset>> sounds
    ) : ITimelineTrackCheckpoint
    {
        public void Validate(TimelineEvaluationContext context)
        {
            binder._output.Validate(target);
            foreach (var (id, sound) in sounds)
                if (
                    !binder._sounds.TryGetValue(id, out var current)
                    || !ReferenceEquals(current, sound)
                    || current.HasFailed
                )
                    throw new InvalidOperationException("Timeline audio residency changed since capture.");
        }

        public void Restore(TimelineEvaluationContext context)
        {
            binder.StopVoices();
            binder._entered.Clear();
            // An entered clip with no voice starts on its next normal playing evaluation.
            foreach (var (clip, entity) in entered)
                binder._entered.Add(clip, entity);
        }
    }
}
