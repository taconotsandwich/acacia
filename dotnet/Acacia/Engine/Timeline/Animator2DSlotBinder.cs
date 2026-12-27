#nullable enable
using Acacia.Engine.Animation2D;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Binder for <see cref="TimelineAnimator2DSlotClip"/>, applying slot attachment and optional
/// tint overrides while the clip is active and clearing them on exit.
/// </summary>
internal sealed class Animator2DSlotBinder : ITrackBinder, ITimelineCheckpointBinder
{
    private readonly Action<Entity, string, string?, Color?> _apply;
    private readonly Action<Entity, string, bool> _clear;

    public Animator2DSlotBinder()
        : this(ApplyOnAnimator, ClearOnAnimator) { }

    internal Animator2DSlotBinder(Action<Entity, string, string?, Color?> apply, Action<Entity, string, bool> clear)
    {
        _apply = apply;
        _clear = clear;
    }

    internal Dictionary<TimelineClipId, (string Slot, string? Attachment, Color? Tint)> Active { get; } = new();

    public void OnClipEnter(Entity entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimator2DSlotClip slotClip)
            throw new ArgumentException("Animator2DSlotBinder requires a TimelineAnimator2DSlotClip.", nameof(clip));
        if (entity.Bits == 0)
            return;
        Active[slotClip.Id] = (slotClip.SlotName, slotClip.AttachmentName, slotClip.Tint);
        _apply(entity, slotClip.SlotName, slotClip.AttachmentName, slotClip.Tint);
    }

    public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) { }

    public void OnClipExit(Entity entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimator2DSlotClip slotClip)
            throw new ArgumentException("Animator2DSlotBinder requires a TimelineAnimator2DSlotClip.", nameof(clip));
        if (!Active.Remove(slotClip.Id, out var state))
            return;
        if (entity.Bits != 0)
            _clear(entity, state.Slot, state.Tint.HasValue);
    }

    private static void ApplyOnAnimator(Entity entity, string slotName, string? attachmentName, Color? tint)
    {
        var node = new Node(entity);
        var animator = node.Get<Animator2D>()
            ?? throw new InvalidOperationException("Timeline Animator2DSlot target does not have an Animator2D.");
        if (!animator.TryGetSlotIndex(slotName, out var slot))
            return;
        animator.SetSlotAttachment(slot, attachmentName);
        if (tint.HasValue && node.Get<SkeletonRenderer>() is { } renderer)
            renderer.SetSlotTintOverride(slot.Value, new SlotTintOverride2D(tint.Value));
    }

    private static void ClearOnAnimator(Entity entity, string slotName, bool clearTint)
    {
        var node = new Node(entity);
        var animator = node.Get<Animator2D>();
        if (animator is null)
            return;
        if (!animator.TryGetSlotIndex(slotName, out var slot))
            return;
        animator.ClearSlotAttachmentOverride(slot);
        if (clearTint && node.Get<SkeletonRenderer>() is { } renderer)
            renderer.ClearSlotTintOverride(slot.Value);
    }

    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context)
    {
        if (!context.Bindings.TryGetEntity(context.Track.BindingId, out var entity))
            throw new InvalidOperationException("Animator2DSlot binding is missing.");
        return new Checkpoint(this, entity, new(Active));
    }

    private sealed class Checkpoint(
        Animator2DSlotBinder binder,
        Entity entity,
        Dictionary<TimelineClipId, (string Slot, string? Attachment, Color? Tint)> active
    ) : ITimelineTrackCheckpoint
    {
        public void Validate(TimelineEvaluationContext context)
        {
            if (entity.Bits == 0)
                throw new InvalidOperationException("Animator2DSlot checkpoint entity is empty.");
        }

        public void Restore(TimelineEvaluationContext context)
        {
            foreach (var old in binder.Active.Values)
                binder._clear(entity, old.Slot, old.Tint.HasValue);
            binder.Active.Clear();
            foreach (var pair in active)
            {
                binder.Active.Add(pair.Key, pair.Value);
                binder._apply(entity, pair.Value.Slot, pair.Value.Attachment, pair.Value.Tint);
            }
        }
    }
}
