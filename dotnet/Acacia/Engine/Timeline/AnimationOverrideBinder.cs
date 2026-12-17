using Acacia.Engine.Animation3D;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineAnimationOverrideClip"/>. While the clip is active,
/// the named <c>AnimationGraph</c> float parameter is driven by the clip's curve; the binder
/// snapshots the pre-override value on enter and restores it on exit so the underlying graph's
/// own parameter resumes once the timeline releases control.
/// </summary>
/// <remarks>
/// <para>
/// Hand-written rather than generated because the snapshot/restore lifecycle has no
/// per-track variability.
/// </para>
/// <para>
/// Snapshots live on the binder instance, keyed by clip id. Each <see cref="TimelinePlayer"/>
/// owns its own binder, so players sharing one asset each restore the value they captured,
/// and back-to-back clips on one track never overwrite each other's snapshot.
/// </para>
/// </remarks>
internal sealed partial class AnimationOverrideBinder : ITrackBinder<float>, ITimelineCheckpointBinder
{
    private readonly Func<EntityRef, string, float> _read;
    private readonly Action<EntityRef, string, float> _write;

    public AnimationOverrideBinder()
        : this(ReadParameter, WriteParameter) { }

    // Engine tests have no live world, so they replace the two Animator3D parameter calls.
    internal AnimationOverrideBinder(Func<EntityRef, string, float> read, Action<EntityRef, string, float> write)
    {
        _read = read;
        _write = write;
    }

    /// <summary>Pre-override parameter values captured on enter and consumed on exit.</summary>
    internal Dictionary<TimelineClipId, float> Snapshots { get; } = new();

    /// <inheritdoc/>
    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime)
    {
        if (clip is not TimelineAnimationOverrideClip overrideClip)
            throw new ArgumentException(
                "AnimationOverrideBinder requires a TimelineAnimationOverrideClip.",
                nameof(clip)
            );
        // A curve with no keys has no value to write; sampling it would write 0.
        if (overrideClip.Curve.Keys.Count == 0)
            return;
        Apply(entity, overrideClip.Curve.Sample(localTime), overrideClip.ParameterName);
    }

    /// <inheritdoc/>
    public void Apply(EntityRef entity, float value)
    {
        throw new InvalidOperationException(
            "Animation override tracks require Evaluate with a TimelineAnimationOverrideClip parameter name."
        );
    }

    private void Apply(EntityRef entity, float value, string parameterName)
    {
        if (entity.Inner.Bits == 0)
            throw new InvalidOperationException("Timeline animation override target is empty.");
        _write(entity, parameterName, value);
    }

    /// <inheritdoc/>
    public void OnClipEnter(EntityRef entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimationOverrideClip overrideClip)
            throw new ArgumentException(
                "AnimationOverrideBinder requires a TimelineAnimationOverrideClip.",
                nameof(clip)
            );

        // A failed enter must not leave an earlier value behind for a later exit to restore.
        Snapshots.Remove(overrideClip.Id);
        if (entity.Inner.Bits == 0)
            throw new InvalidOperationException("Timeline animation override target is empty.");
        Snapshots[overrideClip.Id] = _read(entity, overrideClip.ParameterName);
    }

    /// <inheritdoc/>
    public void OnClipExit(EntityRef entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimationOverrideClip overrideClip)
            throw new ArgumentException(
                "AnimationOverrideBinder requires a TimelineAnimationOverrideClip.",
                nameof(clip)
            );

        // Consume the snapshot before restoring so a failed restore does not leave it behind.
        if (!Snapshots.Remove(overrideClip.Id, out float snapshotValue))
            return;
        Apply(entity, snapshotValue, overrideClip.ParameterName);
    }

    private static float ReadParameter(EntityRef entity, string parameterName) =>
        RequireAnimator(entity).GetFloatByName(parameterName);

    private static void WriteParameter(EntityRef entity, string parameterName, float value) =>
        RequireAnimator(entity).SetFloatByName(parameterName, value);

    private static Animator3D RequireAnimator(EntityRef entity) =>
        new Node(entity.Inner).Get<Animator3D>()
        ?? throw new InvalidOperationException(
            "Timeline animation override target does not have an Animator3D component."
        );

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
