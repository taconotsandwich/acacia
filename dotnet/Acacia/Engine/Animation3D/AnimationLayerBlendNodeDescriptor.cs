#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationLayerBlendNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Base,
    AnimationNodeId Overlay,
    AnimationParameterId AlphaParameter,
    AnimationBoneMask? Mask
) : AnimationNodeDescriptor(Id, AnimationNodeKind.LayerBlend);
