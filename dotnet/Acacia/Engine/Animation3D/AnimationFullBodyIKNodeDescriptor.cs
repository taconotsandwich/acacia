#nullable enable
using Acacia.Engine.Input;

namespace Acacia.Engine.Animation3D;

public sealed record AnimationFullBodyIKNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    IReadOnlyList<AnimationFullBodyIKEffector> Effectors,
    IReadOnlyList<AnimationFullBodyIKBoneSetting> BoneSettings,
    AnimationFullBodyIKSolverSettings Solver
) : AnimationNodeDescriptor(Id, AnimationNodeKind.FullBodyIK);
