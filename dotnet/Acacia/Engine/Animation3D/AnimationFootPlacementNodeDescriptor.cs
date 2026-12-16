#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationFootPlacementNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    BoneIndex LeftFoot,
    BoneIndex RightFoot,
    IReadOnlyList<BoneIndex> LeftIkChain,
    IReadOnlyList<BoneIndex> RightIkChain,
    BoneIndex Hip,
    AnimationFootPlacementSettings Settings
) : AnimationNodeDescriptor(Id, AnimationNodeKind.FootPlacement);
