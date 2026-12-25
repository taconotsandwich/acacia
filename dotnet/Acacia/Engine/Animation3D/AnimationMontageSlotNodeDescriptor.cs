#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationMontageSlotNodeDescriptor(
    AnimationNodeId Id,
    AnimationSlot Slot,
    AnimationNodeId Source,
    BoneMask? Mask
) : AnimationNodeDescriptor(Id, AnimationNodeKind.MontageSlot);
