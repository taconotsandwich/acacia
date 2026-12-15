#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationBlendNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId A,
    AnimationNodeId B,
    AnimationParameterId AlphaParameter
) : AnimationNodeDescriptor(Id, AnimationNodeKind.Blend);
