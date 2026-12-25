#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Input;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationIKTwoBoneNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    BoneIndex Root,
    BoneIndex Mid,
    BoneIndex Tip,
    AnimationParameterId Target,
    AnimationParameterId Pole,
    AnimationParameterId Weight
) : AnimationNodeDescriptor(Id, AnimationNodeKind.IKTwoBone);
