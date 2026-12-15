#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationAdditiveBlendNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Base,
    AnimationNodeId Additive,
    AnimationParameterId AlphaParameter
) : AnimationNodeDescriptor(Id, AnimationNodeKind.AdditiveBlend);
