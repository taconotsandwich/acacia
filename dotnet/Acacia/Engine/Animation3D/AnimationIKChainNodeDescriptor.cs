#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Input;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationIKChainNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    IReadOnlyList<BoneIndex> Chain,
    AnimationParameterId Target,
    AnimationParameterId? Pole,
    AnimationParameterId Weight,
    ChainIKSolver Solver,
    byte MaxIterations,
    float ConvergenceThreshold,
    float SoftReach
) : AnimationNodeDescriptor(Id, AnimationNodeKind.IKChain);
