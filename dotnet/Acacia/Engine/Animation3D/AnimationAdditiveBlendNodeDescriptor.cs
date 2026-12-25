#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationAdditiveBlendNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Base,
    AnimationNodeId Additive,
    AnimationParameterId AlphaParameter
) : AnimationNodeDescriptor(Id, AnimationNodeKind.AdditiveBlend);
