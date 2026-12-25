#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationBlendNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId A,
    AnimationNodeId B,
    AnimationParameterId AlphaParameter
) : AnimationNodeDescriptor(Id, AnimationNodeKind.Blend);
