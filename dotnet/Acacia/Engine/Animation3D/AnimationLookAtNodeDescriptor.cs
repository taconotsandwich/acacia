#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Input;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationLookAtNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    IReadOnlyList<BoneIndex> Chain,
    IReadOnlyList<float> ChainWeights,
    AnimationParameterId Target,
    float ClampHorizontal,
    float ClampVertical,
    float Speed
) : AnimationNodeDescriptor(Id, AnimationNodeKind.LookAt);
