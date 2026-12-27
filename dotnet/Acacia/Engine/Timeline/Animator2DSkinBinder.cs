#nullable enable
using Acacia.Engine.Animation2D;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Binder for <see cref="TimelineAnimator2DSkinClip"/>, applying a <see cref="Skin2DAsset"/>
/// on enter and clearing or restoring it on exit.
/// </summary>
internal sealed class Animator2DSkinBinder : ITrackBinder, ITimelineCheckpointBinder
{
    private readonly Action<Entity, AssetRef<Skin2DAsset>?> _applySkin;

    public Animator2DSkinBinder()
        : this(ApplyOnAnimator) { }

    internal Animator2DSkinBinder(Action<Entity, AssetRef<Skin2DAsset>?> applySkin)
    {
        _applySkin = applySkin;
    }

    internal Dictionary<TimelineClipId, AssetRef<Skin2DAsset>> Active { get; } = new();

    public void OnClipEnter(Entity entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimator2DSkinClip skinClip)
            throw new ArgumentException("Animator2DSkinBinder requires a TimelineAnimator2DSkinClip.", nameof(clip));
        if (entity.Bits == 0 || skinClip.Skin.IsEmpty)
            return;
        Active[skinClip.Id] = skinClip.Skin;
        _applySkin(entity, skinClip.Skin);
    }

    public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) { }

    public void OnClipExit(Entity entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimator2DSkinClip skinClip)
            throw new ArgumentException("Animator2DSkinBinder requires a TimelineAnimator2DSkinClip.", nameof(clip));
        if (!Active.Remove(skinClip.Id))
            return;
        if (entity.Bits != 0)
            _applySkin(entity, null);
    }

    private static void ApplyOnAnimator(Entity entity, AssetRef<Skin2DAsset>? skin)
    {
        var animator = new Node(entity).Get<Animator2D>()
            ?? throw new InvalidOperationException("Timeline Animator2DSkin target does not have an Animator2D.");
        if (skin is { IsEmpty: false })
            animator.SetSkin(skin);
        else
            animator.ClearSkin();
    }

    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context)
    {
        if (!context.Bindings.TryGetEntity(context.Track.BindingId, out var entity))
            throw new InvalidOperationException("Animator2DSkin binding is missing.");
        return new Checkpoint(this, entity, new(Active));
    }

    private sealed class Checkpoint(
        Animator2DSkinBinder binder,
        Entity entity,
        Dictionary<TimelineClipId, AssetRef<Skin2DAsset>> active
    ) : ITimelineTrackCheckpoint
    {
        public void Validate(TimelineEvaluationContext context)
        {
            if (entity.Bits == 0)
                throw new InvalidOperationException("Animator2DSkin checkpoint entity is empty.");
        }

        public void Restore(TimelineEvaluationContext context)
        {
            binder.Active.Clear();
            AssetRef<Skin2DAsset>? last = null;
            foreach (var pair in active)
            {
                binder.Active.Add(pair.Key, pair.Value);
                last = pair.Value;
            }
            binder._applySkin(entity, last);
        }
    }
}
