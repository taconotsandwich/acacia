#nullable enable
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Timeline;

/// <summary>Clip payload for the <c>Animator2DSlot</c> timeline track.</summary>
internal sealed class TimelineAnimator2DSlotClip : TimelineClip
{
    public string SlotName { get; }
    public string? AttachmentName { get; }
    public Color? Tint { get; }

    internal TimelineAnimator2DSlotClip(
        TimelineClipId id,
        float startTime,
        float duration,
        string slotName,
        string? attachmentName,
        Color? tint
    )
        : base(id, startTime, duration)
    {
        ArgumentException.ThrowIfNullOrEmpty(slotName);
        SlotName = slotName;
        AttachmentName = attachmentName;
        Tint = tint;
    }
}
