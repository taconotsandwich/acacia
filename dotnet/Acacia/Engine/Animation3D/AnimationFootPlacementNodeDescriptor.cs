#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Input;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationFootPlacementNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    BoneIndex LeftFoot,
    BoneIndex RightFoot,
    IReadOnlyList<BoneIndex> LeftIKChain,
    IReadOnlyList<BoneIndex> RightIKChain,
    BoneIndex Hip,
    AnimationFootPlacementSettings Settings
) : AnimationNodeDescriptor(Id, AnimationNodeKind.FootPlacement);
