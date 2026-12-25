#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationLayerBlendNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Base,
    AnimationNodeId Overlay,
    AnimationParameterId AlphaParameter,
    BoneMask? Mask
) : AnimationNodeDescriptor(Id, AnimationNodeKind.LayerBlend);
