#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationMontageSlotNodeDescriptor(
    AnimationNodeId Id,
    AnimationSlot Slot,
    AnimationNodeId Source,
    AnimationBoneMask? Mask
) : AnimationNodeDescriptor(Id, AnimationNodeKind.MontageSlot);
