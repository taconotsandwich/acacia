#nullable enable
using Acacia.Engine.Animation2D;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Binder for <see cref="TimelineAnimationOverride2DClip"/>, driving an
/// <see cref="AnimationGraph2DAsset"/> float parameter while the clip is active and restoring
/// the pre-override value on exit.
/// </summary>
internal sealed class AnimationOverride2DBinder : ITrackBinder<float>, ITimelineCheckpointBinder
{
    private readonly Func<Entity, string, float> _read;
    private readonly Action<Entity, string, float> _write;

    public AnimationOverride2DBinder()
        : this(ReadParameter, WriteParameter) { }

    internal AnimationOverride2DBinder(Func<Entity, string, float> read, Action<Entity, string, float> write)
    {
        _read = read;
        _write = write;
    }

    internal Dictionary<TimelineClipId, float> Snapshots { get; } = new();

    public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime)
    {
        if (clip is not TimelineAnimationOverride2DClip overrideClip)
            throw new ArgumentException(
                "AnimationOverride2DBinder requires a TimelineAnimationOverride2DClip.",
                nameof(clip)
            );
        if (overrideClip.Curve.Keys.Count == 0)
            return;
        Apply(entity, overrideClip.Curve.Sample(localTime), overrideClip.ParameterName);
    }

    public void Apply(Entity entity, float value)
    {
        throw new InvalidOperationException(
            "AnimationOverride2D tracks require Evaluate with a TimelineAnimationOverride2DClip."
        );
    }

    private void Apply(Entity entity, float value, string parameterName)
    {
        if (entity.Bits == 0)
            throw new InvalidOperationException("Timeline AnimationOverride2D target is empty.");
        _write(entity, parameterName, value);
    }

    public void OnClipEnter(Entity entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimationOverride2DClip overrideClip)
            throw new ArgumentException(
                "AnimationOverride2DBinder requires a TimelineAnimationOverride2DClip.",
                nameof(clip)
            );
        Snapshots.Remove(overrideClip.Id);
        if (entity.Bits == 0)
            throw new InvalidOperationException("Timeline AnimationOverride2D target is empty.");
        Snapshots[overrideClip.Id] = _read(entity, overrideClip.ParameterName);
    }

    public void OnClipExit(Entity entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimationOverride2DClip overrideClip)
            throw new ArgumentException(
                "AnimationOverride2DBinder requires a TimelineAnimationOverride2DClip.",
                nameof(clip)
            );
        if (!Snapshots.Remove(overrideClip.Id, out float snapshotValue))
            return;
        Apply(entity, snapshotValue, overrideClip.ParameterName);
    }

    private static float ReadParameter(Entity entity, string parameterName) =>
        RequireAnimator(entity).GetFloatByName(parameterName);

    private static void WriteParameter(Entity entity, string parameterName, float value) =>
        RequireAnimator(entity).SetFloatByName(parameterName, value);

    private static Animator2D RequireAnimator(Entity entity) =>
        new Node(entity).Get<Animator2D>()
        ?? throw new InvalidOperationException("Timeline AnimationOverride2D target does not have an Animator2D.");

    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context)
    {
        if (!context.Bindings.TryGetEntity(context.Track.BindingId, out var entity))
            throw new InvalidOperationException("AnimationOverride2D binding is missing.");
        var values = new Dictionary<string, float>(StringComparer.Ordinal);
        foreach (var clip in context.Track.Clips)
        {
            if (clip is not TimelineAnimationOverride2DClip overrideClip)
                throw new NotSupportedException("AnimationOverride2D checkpoint requires override clips.");
            values.TryAdd(overrideClip.ParameterName, _read(entity, overrideClip.ParameterName));
        }
        return new Checkpoint(this, entity, new(Snapshots), values);
    }

    private sealed class Checkpoint(
        AnimationOverride2DBinder binder,
        Entity entity,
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
